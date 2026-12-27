//! The same data source answers resource calls on the Apple session worker and in a carrier.
use super::*;
use exact_engine_carrier::{live, Generated, Inputs};
use std::process::Command;

pub use live::Selection;

pub const MAC_STANDALONE: &str = "Live queries from rust.module.package need a standalone macOS build. Run `exact build macos` from source without a host pack.";

pub const IOS_STANDALONE: &str = "Live queries from rust.module.package need a standalone iOS build with the direct profile. Run `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned` from source without a host pack, and add `--release` for a release. Sign device bundles separately.";

/// The crate that answers live queries. One in `rust/` has fixed answers instead.
pub fn package<'a>(app: &Path, manifest: &'a contract::Manifest) -> Option<&'a str> {
    let package = manifest.json.pointer("/rust/module/package")?.as_str()?;
    unanswered(app).then_some(package)
}

/// Whether no other provider answers the app's sources.
pub fn unanswered(app: &Path) -> bool {
    !app.join("rust").is_dir() && !app.join("app.ts").is_file() && !app.join("app.ibc").is_file()
}

pub fn ios(
    app: &Path,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
    origin: bool,
) -> std::result::Result<Option<Box<Selection>>, String> {
    let Some(name) = package(app, manifest).filter(|_| exact_core_plan::has_app_sources(plan))
    else {
        return Ok(None);
    };
    if !manifest.data_actor().is_empty() {
        return Err(
            "Remove dataActor for rust.module.package queries, or implement the actor in app.ts."
                .into(),
        );
    }
    // An app with its own Canvas drawer opens in development without answers. A release refuses its queries.
    if selection::app_drawers_requested(plan, app, false) && !manifest.draws_in_rust() {
        return Ok(None);
    }
    select(app, name, plan, origin).map(Box::new).map(Some)
}

pub fn select(
    app: &Path,
    package: &str,
    plan: &exact_plan::Plan,
    origin: bool,
) -> std::result::Result<Selection, String> {
    let refusal = |why: &str| {
        format!("rust.module.package `{package}` {why}. Use resource queries in a standalone app or export the sources from app.ts instead.")
    };
    let sends_to_app = || {
        plan.actions.iter().any(|action| {
            exact_plan::bytecode::instructions_of(plan.code_at(action.body))
                .flatten()
                .any(|step| {
                    step.op == exact_plan::Opcode::Send
                        && exact_core_plan::app_source_names(plan)
                            .any(|name| name == plan.str(exact_plan::StrId(step.args[1] as u32)))
                })
        })
    };
    if origin
        || sends_to_app()
        || exact_core_plan::app_source_names(plan).any(|name| {
            !plan
                .resources
                .iter()
                .any(|row| plan.str(row.source) == name)
        })
    {
        return Err(refusal("can only answer resource queries"));
    }
    if native_views::local::has_calls(plan) {
        return Err(refusal("cannot also dispatch local module calls"));
    }
    if app.join("app.ibc").is_dir() {
        return Err(refusal("needs the app.ibc directory removed"));
    }
    if app.join("delivery.json").exists() {
        return Err(refusal("needs a build without delivery.json"));
    }
    let selected = live::selection(app, package)
        .map_err(|why| refusal(&format!("needs a live data crate. {why}")))?;
    if selected.drawing {
        return Err(refusal("cannot also export a Canvas drawer"));
    }
    Ok(selected)
}

pub(super) const LIBRARY: &str = "exact_query_product";

pub(super) fn command(
    out: &Path,
    target: &Path,
    package: &str,
    piece: &str,
    selected: &Selection,
    args: &mut Vec<String>,
) -> Result<Command> {
    let dir = out.join("query-link");
    fs::create_dir_all(&dir)?;
    let folder = format!("apple/{piece}");
    let mut crates: Vec<(&str, &str, &[&str])> = vec![
        ("exact-apple-session", "apple", &[]),
        ("exact-engine-carrier", "engine/carrier", &[]),
    ];
    if piece != "session" {
        crates.push((package, &folder, &[]));
    }
    let generated = Generated {
        head: "[package]\nname = \"exact-query-product\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\npath = \"link.rs\"\n",
        crates: &crates,
    };
    let inputs = Inputs::checkout(&selected.data, &selected.package, &root(), &generated)?;
    let manifest = dir.join("Cargo.toml");
    fs::write(&manifest, inputs.manifest())?;
    let host = package.replace('-', "_");
    let make = exact_engine_carrier::construct(&selected.constructor);
    let source = format!(
        r#"extern crate {host};
#[no_mangle]
pub fn exact_open_queries() -> exact_apple_session::mac_calls::Queries {{
    let mut adapter = exact_engine_carrier::Adapter({make});
    Box::new(move |name, args| adapter.answer(name, args))
}}
"#
    );
    let link = dir.join("link.rs");
    if fs::read(&link).ok().as_deref() != Some(source.as_bytes()) {
        fs::write(link, source)?;
    }
    args.extend([
        "--manifest-path".into(),
        manifest.to_str().ok_or("query path is not UTF-8")?.into(),
    ]);
    let shim = canvas::Shim {
        manifest,
        features: &[],
        data: selected.data.clone(),
        inputs,
    };
    shim.cargo(target, args)
}

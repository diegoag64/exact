//! The shaders of an app's surfaces, for the program that the build generates (LLP 1009).
use crate::{GameTarget, ShaderRequest, bake_game, reflect_wgsl, rewrite::check_entry};
use exact_gpu_device::Stages;
use exact_gpu_manifest::{MetalMathMode, MetalTarget, binding_kind_compatible, sha256};
use exact_gpu_surface::{Bundle, Pipeline, Surface};
use std::process::ExitCode;

/// The exit code of [`bake_surfaces`] when standard output holds a refusal for the author.
/// Cargo answers 101 for a crate that does not build.
pub const REFUSED: u8 = 3;

/// Writes the [`Bundle`] of `S`, which `app.json` calls `name` and which is in `krate`.
pub fn bake_surface<S: Surface>(
    name: &str,
    krate: &str,
    target: MetalTarget,
) -> Result<Vec<u8>, String> {
    if !S::ARGS.is_empty() {
        return Err(format!(
            "surface {name:?} cannot take arguments yet. Send the setting with postMessage."
        ));
    }
    let layouts: Vec<_> = S::PIPELINES.iter().map(Pipeline::vertices).collect();
    let mut keys = Vec::new();
    let mut requests = Vec::new();
    for (index, (pipeline, vertices)) in S::PIPELINES.iter().zip(&layouts).enumerate() {
        let file = pipeline.wgsl.file;
        let refuse =
            |line: &str, why: &str| format!("{krate} PIPELINES[{index}], {file}{line}: {why}");
        let wgsl = pipeline
            .wgsl
            .text
            .ok_or_else(|| refuse("", "bake without the exact_baked_shaders cfg"))?;
        let (key, reflection) = reflect_wgsl(wgsl).map_err(|report| {
            let line = report.split_once("wgsl:").map_or("", |(_, at)| at);
            let line = line.split(':').next().unwrap_or_default();
            let what = report.lines().next().unwrap_or_default();
            refuse(&format!(":{line}"), what.trim_start_matches("error: "))
        })?;
        for (stage, entry, vertices) in [
            (Stages::Vertex, pipeline.vertex, vertices.as_slice()),
            (Stages::Fragment, pipeline.fragment, &[]),
        ] {
            check_entry(&reflection, stage, entry.as_bytes(), vertices)
                .map_err(|why| refuse("", &why))?;
        }
        let used = reflection
            .entries
            .iter()
            .filter(|e| [pipeline.vertex, pipeline.fragment].contains(&e.name.as_str()));
        for used in used.flat_map(|entry| &entry.bindings) {
            let (group, binding, kind) = (used.group, used.binding, used.kind);
            let stage = used.visibility;
            let declared = pipeline.bindings.iter().any(|b| {
                (0, b.binding) == (group, binding)
                    && binding_kind_compatible(b.kind, kind)
                    && [stage, Stages::VertexFragment].contains(&b.visibility)
            });
            if !declared {
                let why = format!(
                    "bindings lacks @group({group}) @binding({binding}), a {kind:?} for {stage:?}. Declare it, in group 0."
                );
                return Err(refuse("", &why));
            }
        }
        keys.push(key);
        requests.push(ShaderRequest {
            source_sha256: sha256(wgsl.as_bytes()),
            wgsl,
            vertices,
        });
    }
    let target = GameTarget::Metal(target, MetalMathMode::DefaultFast);
    let manifest = bake_game(&[(name, requests)].into(), name, &target)?;
    let manifest = &manifest;
    Ok(Bundle { keys, manifest }.encode())
}

/// Writes each `(file, bundle)`, or prints the first refusal.
pub fn write_surfaces(
    bundles: impl IntoIterator<Item = (&'static str, Result<Vec<u8>, String>)>,
) -> ExitCode {
    for (file, bundle) in bundles {
        let written =
            bundle.and_then(|b| std::fs::write(file, b).map_err(|e| format!("{file}: {e}")));
        if let Err(why) = written {
            println!("{why}");
            return ExitCode::from(REFUSED);
        }
    }
    ExitCode::SUCCESS
}

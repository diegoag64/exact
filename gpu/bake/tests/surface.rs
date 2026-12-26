//! What a bake refuses in an app's `PIPELINES`, by place and line (LLP 1009).
use exact_gpu_bake::bake_surface;
use exact_gpu_manifest::MetalTarget;
use exact_gpu_surface::*;

const FILL: &str = "@vertex fn corner() -> @builtin(position) vec4f { return vec4f(); }
@fragment fn fill() -> @location(0) vec4f { return vec4f(); }
@group(0) @binding(2) var<uniform> tint: vec4f;
@fragment fn tinted() -> @location(0) vec4f { return tint; }
@group(0) @binding(1) var picture: texture_2d<f32>;
@fragment fn copied(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return textureLoad(picture, vec2i(at.xy), 0);
}
";
const fn bound(binding: u32, visibility: Stages, kind: BindingKind) -> BindingLayout {
    BindingLayout {
        binding,
        visibility,
        kind,
    }
}
const COPIED: Pipeline = Pipeline {
    bindings: &[bound(1, Stages::VertexFragment, BindingKind::Texture)],
    ..pipeline(FILL, "copied")
};
const WRONG_STAGE: Pipeline = Pipeline {
    bindings: &[bound(2, Stages::Vertex, BindingKind::Uniform)],
    ..pipeline(FILL, "tinted")
};

const fn pipeline(text: &'static str, fragment: &'static str) -> Pipeline {
    let file = "cells.wgsl";
    let text = Some(text);
    Pipeline {
        wgsl: Shader { file, text },
        vertex: "corner",
        fragment,
        instance: &[],
        bindings: &[],
        topology: Topology::TriangleStrip,
        blend: Blend::Replace,
    }
}

macro_rules! surface {
    ($name:ident, $args:expr, $pipeline:expr) => {
        struct $name;
        impl Surface for $name {
            const ARGS: &'static [Arg] = $args;
            const PIPELINES: &'static [Pipeline] = &[$pipeline];
            fn new(_cx: &mut Cx) -> Result<Self, Refusal> {
                Ok(Self)
            }
            fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
                Ok(())
            }
            fn draw(&mut self, _view: &View, _gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
                Ok(Next::Rest)
            }
        }
    };
}
surface!(
    Broken,
    &[],
    pipeline("\n\nfn corner() -> nothing {}", "fill")
);
surface!(NoEntry, &[], pipeline(FILL, "missing"));
surface!(Unbound, &[], pipeline(FILL, "tinted"));
surface!(Copied, &[], COPIED);
surface!(WrongStage, &[], WRONG_STAGE);
surface!(Settings, &[Arg::number("size")], pipeline(FILL, "fill"));

fn refusal<S: Surface>() -> String {
    bake_surface::<S>("terminal", "terminal_view", MetalTarget::MacOs).unwrap_err()
}

#[test]
fn a_shader_error_names_its_pipeline_file_and_line() {
    let why = refusal::<Broken>();
    let place = "terminal_view PIPELINES[0], cells.wgsl:3: ";
    assert!(why.starts_with(place), "{why}");
    assert!(why.contains("nothing") && !why.contains('\n'), "{why}");
}

#[test]
fn a_pipeline_names_the_entries_and_bindings_of_its_shader() {
    let place = "terminal_view PIPELINES[0], cells.wgsl: ";
    let why = refusal::<NoEntry>();
    assert!(why.starts_with(place) && why.contains("`missing`"), "{why}");
    let why = refusal::<Unbound>();
    assert!(why.starts_with(place), "{why}");
    assert!(
        why.contains("bindings lacks @group(0) @binding(2), a Uniform for Fragment."),
        "{why}"
    );
    assert_eq!(refusal::<WrongStage>(), why);
}

/// `textureLoad` does not filter, and a device takes either kind of texture for it.
#[test]
fn a_texture_that_is_read_without_a_filter_can_be_declared_as_either_kind() {
    bake_surface::<Copied>("terminal", "terminal_view", MetalTarget::MacOs).unwrap();
}

#[test]
fn a_surface_with_arguments_is_refused() {
    let expected =
        "surface \"terminal\" cannot take arguments yet. Send the setting with postMessage.";
    assert_eq!(refusal::<Settings>(), expected);
}

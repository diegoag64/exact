//! Stereo frames (`XrStereo`): both eyes drawn in one multiview pass match
//! each eye drawn on its own, layer for layer. Every immersive frame draws
//! under the immersive profile (`profile.rs`): direct (tonemapped into the
//! eye's layer, no HDR image) at the game's samples, and with a stage of
//! known extent one cached sun shadow layer fit to it. A game that asks for
//! the real room behind it (`Game::xr_passthrough`) gets, where the host can
//! show the room, a frame with no sky whose alpha is the world's coverage.
#![cfg(not(target_arch = "wasm32"))]
use exact_game::*;
use exact_game_render::WorldSurface;
use exact_gpu::{fixture, wgpu, Frame, Surface, XrStereo};

#[derive(Default, Args)]
struct Settings {
    water: bool,
    one_sample: bool,
    /// A stage of known extent: the profile's fixed, cached shadow layer.
    staged: bool,
    /// The real room behind the world, where the headset can show it.
    room: bool,
    /// At a quarter of its brightness.
    dusk: bool,
}
struct Diorama;
impl Game for Diorama {
    const ID: &'static str = "stereo-diorama";
    type Args = Settings;
    fn samples(a: &Settings) -> SceneSamples {
        if a.one_sample {
            SceneSamples::One
        } else {
            SceneSamples::Four
        }
    }
    fn setup(w: &mut World, a: &Settings) {
        w.insert_resource(Environment {
            zenith: [0.2, 0.35, 0.7],
            horizon: [0.7, 0.75, 0.8],
            ground: [0.3, 0.25, 0.2],
            bloom: None,
            fog: Some(Fog::linear(14., 60.)),
            exposure: 0.8,
            ..Default::default()
        });
        if a.water {
            w.insert_resource(Water::at(-0.2));
        }
        w.spawn((
            Transform::default().looking_at(Vec3::new(-0.4, -1.0, -0.3), Vec3::Y),
            DirectionalLight {
                illuminance: 4000.,
                ..Default::default()
            },
        ));
        w.spawn((
            Transform::default().looking_at(Vec3::new(0.5, -0.4, 0.6), Vec3::Y),
            DirectionalLight {
                illuminance: 2000.,
                shadows: false,
                color: [0.6, 0.7, 1.0],
            },
        ));
        w.spawn((
            Transform::at(0., 0., 0.),
            Mesh::plane(6., 6.),
            Material::rgb(0.55, 0.6, 0.45),
        ));
        for (i, (x, z)) in [
            (-1.5, -1.0),
            (0.0, -2.0),
            (1.4, -0.4),
            (-0.4, 0.9),
            (2.2, -3.5),
        ]
        .into_iter()
        .enumerate()
        {
            w.spawn((
                Transform::at(x, 0.4 + 0.15 * i as f32, z),
                Mesh::cube(0.6 + 0.1 * i as f32),
                Material::rgb(0.8 - 0.1 * i as f32, 0.3 + 0.1 * i as f32, 0.4),
            ));
        }
        w.spawn((
            Transform::at(0.6, 0.5, 0.4),
            Mesh::sphere(0.45),
            Material::rgb(0.9, 0.85, 0.8),
        ));
        w.spawn((
            Transform::at(-0.7, 0.5, 0.1),
            PointLight {
                color: [1.0, 0.4, 0.1],
                intensity: 6000.,
                range: 3.,
                ..Default::default()
            },
        ));
        // A fountain of dots: quads in the translucent pass.
        w.spawn((
            Transform::at(0.9, 0.2, 1.6),
            Emitter {
                rate: 60.,
                lifetime: 2.,
                speed: 1.2,
                size: [0.3, 0.1],
                color: [[1.0, 0.85, 0.3, 0.9], [1.0, 0.3, 0.1, 0.0]],
                ..Default::default()
            },
        ));
        if a.room {
            // A pane of glass against the sky: a blend over the open room.
            w.spawn((
                Transform::at(0.2, 3.3, -3.0),
                Mesh::cube(1.0),
                Material::rgb(0.2, 0.5, 0.9).alpha(0.5),
            ));
        }
        // A held item with its own field of view, which a headset leaves out.
        w.spawn((
            Transform::at(-0.2, 1.4, 2.4),
            Mesh::cube(0.3),
            Material::rgb(0.2, 0.8, 0.5),
            ViewModel,
        ));
        w.spawn((
            Transform::at(0., 2., 6.),
            Camera {
                viewmodel_fov_y_degrees: Some(40.),
                ..Default::default()
            },
        ));
    }
    fn xr_stage(_: &World, a: &Settings) -> XrStage {
        // World metres where they are (the eyes below are in world units),
        // with the scene's extent known.
        XrStage {
            extent: if a.staged { 8.0 } else { 0.0 },
            ..Default::default()
        }
    }
    fn xr_passthrough(_: &World, a: &Settings) -> Option<f32> {
        a.room.then_some(if a.dusk { 0.25 } else { 1.0 })
    }
    fn tick(_: &mut World, _: &Input, _: &Settings) {}
}

const CASES: [(bool, bool, bool); 4] = [
    (false, false, false),
    (true, false, false),
    (false, true, false),
    (false, false, true),
];

/// An off-centre perspective onto 0–1 depth from tangents on each side.
fn frustum(left: f32, right: f32, down: f32, up: f32, near: f32, far: f32) -> Mat4 {
    let (w, h) = (right + left, up + down);
    Mat4::from_cols(
        Vec4::new(2.0 / w, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / h, 0.0, 0.0),
        Vec4::new(
            (right - left) / w,
            (up - down) / h,
            far / (near - far),
            -1.0,
        ),
        Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
    )
}

/// A headset's two eyes, 64 mm apart, each with a Quest-like asymmetric field.
fn eyes() -> ([[f32; 16]; 2], [[f32; 16]; 2]) {
    let head = glam::camera::rh::view::look_at_mat4(
        Vec3::new(0.3, 2.2, 4.5),
        Vec3::new(0., 0.4, -0.5),
        Vec3::Y,
    );
    let view = |x: f32| (Mat4::from_translation(Vec3::new(-x, 0., 0.)) * head).to_cols_array();
    let (outer, inner, down, up) = (1.0, 0.84, 0.97, 0.9);
    (
        [view(-0.032), view(0.032)],
        [
            frustum(outer, inner, down, up, 0.05, 100.).to_cols_array(),
            frustum(inner, outer, down, up, 0.05, 100.).to_cols_array(),
        ],
    )
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn stereo_target(gpu: &exact_gpu::Gpu, size: (u32, u32)) -> XrStereo {
    let (views, projections) = eyes();
    XrStereo {
        target: gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("stereo swapchain"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        }),
        size,
        views,
        projections,
        passthrough: false,
        windows: Vec::new(),
    }
}

/// The compared frames' time: the first frame starts the clock at zero, the
/// next runs the world (and its fountain) to here.
const NOW_MS: f64 = 600.;
fn frame(size: (u32, u32)) -> Frame {
    Frame {
        width: size.0 as f32,
        height: size.1 as f32,
        scale: 1.,
        now_ms: NOW_MS,
        seekable: true,
        period_ms: 0.,
        children_generation: 0,
        shader_generation: 0,
        headroom: 1.,
    }
}

struct Difference {
    mean: f64,
    max: u8,
    /// Share of pixels whose largest channel differs by more than 24.
    off: f64,
}

fn difference(a: &fixture::Pixels, b: &fixture::Pixels) -> Difference {
    let (mut sum, mut max, mut off) = (0u64, 0u8, 0usize);
    let pixels = a
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.data.as_chunks::<4>().0);
    for (p, q) in pixels {
        let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap();
        sum += u64::from(d);
        max = max.max(d);
        off += usize::from(d > 24);
    }
    let n = (a.width * a.height) as f64;
    Difference {
        mean: sum as f64 / n,
        max,
        off: off as f64 / n,
    }
}

#[test]
fn one_multiview_pass_draws_what_each_eye_draws_on_its_own() {
    let extra = wgpu::Features::MULTIVIEW | wgpu::Features::MULTISAMPLE_ARRAY;
    let Some(gpu) = fixture::device_or_skip(fixture::device_with(extra)) else {
        return;
    };
    if !gpu.device.features().contains(extra) {
        eprintln!(
            "skipped: {:?} has no multiview",
            gpu.adapter.get_info().name
        );
        return;
    }
    let size = (320, 288);
    for (water, one_sample, staged) in CASES {
        let case = format!(
            "{}{}{}",
            if water { "water" } else { "land" },
            if one_sample { "-1x" } else { "-4x" },
            if staged { "-staged" } else { "" }
        );
        let mut surface = WorldSurface::<Diorama>::default();
        surface
            .bind(
                &[
                    Value::Bool(water),
                    Value::Bool(one_sample),
                    Value::Bool(staged),
                    Value::Bool(false),
                    Value::Bool(false),
                ],
                None,
            )
            .unwrap();
        let stereo = stereo_target(&gpu, size);
        let read = |s: &XrStereo| [0, 1].map(|l| fixture::read_layer(&gpu, &s.target, l).unwrap());
        // Each eye on its own (the per-eye path), then both in one pass,
        // then each on its own again: the same frame three times.
        let per_eye_at = |surface: &mut WorldSurface<Diorama>, now_ms: f64| {
            let views = stereo.layer_views(FORMAT);
            let frame = Frame {
                now_ms,
                ..frame(size)
            };
            surface
                .render_xr(&frame, &gpu.device, &gpu.queue, &views, FORMAT)
                .unwrap();
            surface.submitted();
            assert!(surface.error().is_none(), "{:?}", surface.error());
            read(&stereo)
        };
        per_eye_at(&mut surface, 0.);
        let per_eye = |surface: &mut WorldSurface<Diorama>| per_eye_at(surface, NOW_MS);
        let first = per_eye(&mut surface);
        assert!(
            surface.frame_stats().instances > 7,
            "{case}: the fountain's dots draw"
        );
        let before = surface.frame_stats();
        surface
            .render_xr_stereo(&frame(size), &gpu.device, &gpu.queue, &stereo, FORMAT)
            .unwrap();
        surface.submitted();
        assert!(surface.error().is_none(), "{:?}", surface.error());
        let stats = surface.frame_stats();
        assert_eq!(
            stats.stereo_frames,
            before.stereo_frames + 1,
            "{case}: drawn in one multiview pass"
        );
        // The immersive profile: tonemapped straight into the layers, at
        // the game's samples, with one sun shadow layer.
        assert_eq!(
            stats.direct_frames,
            before.direct_frames + 1,
            "{case}: a direct frame"
        );
        assert_eq!(stats.samples, if one_sample { 1 } else { 4 }, "{case}");
        assert_eq!(stats.cascades, 1, "{case}: one shadow layer");
        let mode = surface.xr_stereo_mode();
        assert_eq!(
            mode,
            if one_sample {
                "multiview-direct-1x"
            } else {
                "multiview-direct-4x"
            },
            "{case}"
        );
        let both = read(&stereo);
        let again = per_eye(&mut surface);
        for eye in 0..2 {
            let name = ["left", "right"][eye];
            first[eye].save(&format!("stereo-{case}-{name}-per-eye"));
            both[eye].save(&format!("stereo-{case}-{name}-multiview"));
            let steady = difference(&first[eye], &again[eye]);
            assert_eq!(steady.max, 0, "{case} {name}: the per-eye frame repeats");
            let d = difference(&first[eye], &both[eye]);
            eprintln!(
                "{case} {name}: mean {:.3}, max {}, {:.3}% of pixels off by more than 24",
                d.mean,
                d.max,
                d.off * 100.
            );
            assert!(
                d.mean < 1.0 && d.off < 0.005,
                "{case} {name}: multiview differs from per-eye: mean {:.3}, off {:.4}",
                d.mean,
                d.off
            );
        }
        // The eyes see the scene from 64 mm apart: the layers differ.
        let parallax = difference(&both[0], &both[1]);
        assert!(
            parallax.mean > 1.0,
            "{case}: the layers are the same picture"
        );
    }
}

/// sRGB's transfer function, a stored byte to linear light.
fn linear(byte: u8) -> f32 {
    let c = f32::from(byte) / 255.;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A game that asks for the real room: where the host can show it, the frame
/// has no sky, and its target holds premultiplied colour with the world's
/// coverage in alpha (zero where nothing drew, part at an MSAA edge and under
/// what blends). Where the host cannot, the frame is the opaque one.
#[test]
fn a_frame_over_the_real_room_stores_the_worlds_coverage() {
    let extra = wgpu::Features::MULTIVIEW | wgpu::Features::MULTISAMPLE_ARRAY;
    let Some(gpu) = fixture::device_or_skip(fixture::device_with(extra)) else {
        return;
    };
    let size = (320, 288);
    for (water, one_sample, dusk) in [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (false, false, true),
    ] {
        let case = format!(
            "{}{}{}",
            if water { "water" } else { "land" },
            if one_sample { "-1x" } else { "-4x" },
            if dusk { "-dusk" } else { "" }
        );
        let mut surface = WorldSurface::<Diorama>::default();
        surface
            .bind(
                &[
                    Value::Bool(water),
                    Value::Bool(one_sample),
                    Value::Bool(false),
                    Value::Bool(true),
                    Value::Bool(dusk),
                ],
                None,
            )
            .unwrap();
        let mut stereo = stereo_target(&gpu, size);
        let draw = |surface: &mut WorldSurface<Diorama>, stereo: &XrStereo, now_ms: f64| {
            let frame = Frame {
                now_ms,
                ..frame(size)
            };
            surface
                .render_xr_stereo(&frame, &gpu.device, &gpu.queue, stereo, FORMAT)
                .unwrap();
            surface.submitted();
            assert!(surface.error().is_none(), "{:?}", surface.error());
            fixture::read_layer(&gpu, &stereo.target, 0).unwrap()
        };
        draw(&mut surface, &stereo, 0.);
        // A host that cannot show the room: the game's sky, every pixel opaque.
        let opaque = draw(&mut surface, &stereo, NOW_MS);
        assert!(!surface.xr_passthrough(), "{case}: no room to show");
        assert!(
            opaque.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
            "{case}: an opaque frame stores alpha one"
        );
        // One that can: the same frame over the room.
        stereo.passthrough = true;
        let room = draw(&mut surface, &stereo, NOW_MS);
        assert!(surface.xr_passthrough(), "{case}: drawn over the room");
        assert!(surface.xr_stereo_mode().contains("direct"), "{case}");
        room.save(&format!("stereo-{case}-room"));
        // Where nothing drew: no colour, and the share of the room hidden.
        let open = if dusk { 191 } else { 0 };
        let (mut clear, mut solid, mut part) = (0usize, 0usize, 0usize);
        for (p, q) in (room.data.as_chunks::<4>().0.iter()).zip(opaque.data.as_chunks::<4>().0) {
            if p[3] == open && p[..3] == [0; 3] {
                clear += 1;
            } else if p[3] == 255 {
                solid += 1;
                // What covers a pixel whole draws as it does in the opaque frame.
                let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap();
                assert!(d <= 2, "{case}: a covered pixel moved by {d}: {p:?} {q:?}");
            } else {
                part += 1;
                assert!(p[3] > open, "{case}: less than the clear's alpha: {p:?}");
            }
            // Premultiplied: no channel holds more light than its coverage
            // lets through (the water's mirror of the sun is brighter).
            if !water {
                let a = f32::from(p[3]) / 255.;
                assert!(
                    p[..3].iter().all(|&c| linear(c) <= a + 0.02),
                    "{case}: colour beyond its coverage: {p:?}"
                );
            }
        }
        let n = (size.0 * size.1) as usize;
        eprintln!("{case}: {clear} clear, {solid} solid, {part} between, of {n}");
        // The sky's part of the picture is clear, the ground's solid, and
        // the pane of glass (and at 4x every edge) lies between.
        assert!(clear > n / 20, "{case}: {clear} pixels show the room");
        assert!(solid > n / 4, "{case}: {solid} pixels are covered");
        assert!(
            part > 200,
            "{case}: {part} pixels between covered and clear"
        );
        // A game that stops asking draws its sky again on the next frame.
        surface
            .bind(
                &[
                    Value::Bool(water),
                    Value::Bool(one_sample),
                    Value::Bool(false),
                    Value::Bool(false),
                    Value::Bool(dusk),
                ],
                None,
            )
            .unwrap();
        let back = draw(&mut surface, &stereo, NOW_MS);
        assert!(!surface.xr_passthrough(), "{case}: the game stopped asking");
        assert!(
            back.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
            "{case}: opaque again"
        );
    }
}

/// A panel under the frame (`XrStereo::windows`): the frame leaves it clear,
/// no colour and no alpha, where nothing nearer is drawn, and draws as before
/// everywhere else. One the ground stands in front of leaves nothing clear.
#[test]
fn a_panel_under_the_frame_is_left_clear_where_nothing_is_nearer() {
    let extra = wgpu::Features::MULTIVIEW | wgpu::Features::MULTISAMPLE_ARRAY;
    let Some(gpu) = fixture::device_or_skip(fixture::device_with(extra)) else {
        return;
    };
    let size = (320, 288);
    // Between the eyes and the scene, facing them; and under the ground.
    let before: [[f32; 3]; 4] = [[-0.2, 1.4, 3.0], [0.6, 1.4, 3.0], [0.6, 1.9, 3.0], [-0.2, 1.9, 3.0]];
    let under: [[f32; 3]; 4] = [[-1.0, -0.5, -1.0], [1.0, -0.5, -1.0], [1.0, -0.5, 1.0], [-1.0, -0.5, 1.0]];
    for one_sample in [false, true] {
        let case = if one_sample { "1x" } else { "4x" };
        let mut surface = WorldSurface::<Diorama>::default();
        let off = Value::Bool(false);
        let args = [off.clone(), Value::Bool(one_sample), off.clone(), off.clone(), off];
        surface.bind(&args, None).unwrap();
        let mut stereo = stereo_target(&gpu, size);
        let draw = |surface: &mut WorldSurface<Diorama>, stereo: &XrStereo, now_ms: f64| {
            let frame = Frame {
                now_ms,
                ..frame(size)
            };
            surface
                .render_xr_stereo(&frame, &gpu.device, &gpu.queue, stereo, FORMAT)
                .unwrap();
            surface.submitted();
            assert!(surface.error().is_none(), "{:?}", surface.error());
            [0, 1].map(|l| fixture::read_layer(&gpu, &stereo.target, l).unwrap())
        };
        draw(&mut surface, &stereo, 0.);
        let opaque = draw(&mut surface, &stereo, NOW_MS);
        assert!(!surface.xr_windows(), "{case}: no windows");
        stereo.windows = vec![before];
        let windowed = draw(&mut surface, &stereo, NOW_MS);
        assert!(surface.xr_windows(), "{case}: the window is left clear");
        let n = (size.0 * size.1) as usize;
        for eye in 0..2 {
            windowed[eye].save(&format!("stereo-window-{case}-{eye}"));
            let (mut clear, mut part) = (0usize, 0usize);
            let pixels = windowed[eye].data.as_chunks::<4>().0.iter();
            for (p, q) in pixels.zip(opaque[eye].data.as_chunks::<4>().0) {
                if p[3] == 0 {
                    assert_eq!(p[..3], [0; 3], "{case}: a clear pixel has no colour");
                    clear += 1;
                } else if p[3] == 255 {
                    let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap();
                    assert!(d <= 2, "{case}: a covered pixel moved by {d}: {p:?} {q:?}");
                } else {
                    part += 1;
                }
            }
            eprintln!("{case} eye {eye}: {clear} clear, {part} at its edge, of {n}");
            assert!(clear > n / 40, "{case} eye {eye}: {clear} pixels left clear");
            assert!(part < n / 50, "{case} eye {eye}: {part} pixels partly clear");
            if one_sample {
                assert_eq!(part, 0, "{case}: one sample has no edge");
            }
        }
        // The ground stands in front of this one: nothing is left clear.
        stereo.windows = vec![under];
        let hidden = draw(&mut surface, &stereo, NOW_MS);
        for eye in 0..2 {
            assert_eq!(
                hidden[eye].data, opaque[eye].data,
                "{case} eye {eye}: a window behind the ground changed the frame"
            );
        }
    }
}

/// Rough cost of a stereo frame: CPU time to encode and submit, and draws,
/// one multiview pass against two per-eye passes (`--ignored --nocapture`).
#[test]
#[ignore]
fn stereo_frame_cost() {
    let extra = wgpu::Features::MULTIVIEW | wgpu::Features::MULTISAMPLE_ARRAY;
    let Some(gpu) = fixture::device_or_skip(fixture::device_with(extra)) else {
        return;
    };
    let size = (1680, 1760);
    for (water, one_sample, staged) in CASES {
        let mut surface = WorldSurface::<Diorama>::default();
        surface
            .bind(
                &[
                    Value::Bool(water),
                    Value::Bool(one_sample),
                    Value::Bool(staged),
                    Value::Bool(false),
                    Value::Bool(false),
                ],
                None,
            )
            .unwrap();
        let stereo = stereo_target(&gpu, size);
        let views = stereo.layer_views(FORMAT);
        let mut run = |multiview: bool| {
            let mut times = Vec::new();
            let mut draws = 0;
            for i in 0..40 {
                let start = std::time::Instant::now();
                if multiview {
                    surface.render_xr_stereo(
                        &frame(size),
                        &gpu.device,
                        &gpu.queue,
                        &stereo,
                        FORMAT,
                    );
                } else {
                    surface.render_xr(&frame(size), &gpu.device, &gpu.queue, &views, FORMAT);
                }
                surface.submitted();
                let cpu = start.elapsed().as_secs_f64() * 1e3;
                gpu.device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .unwrap();
                let total = start.elapsed().as_secs_f64() * 1e3;
                if i >= 10 {
                    times.push((cpu, total));
                }
                // A per-eye frame's stats are both eyes' summed (`encode_eyes`).
                draws = surface.frame_stats().draws;
            }
            times.sort_by(|a, b| a.0.total_cmp(&b.0));
            let median = times[times.len() / 2];
            (median, draws)
        };
        let ((eye_cpu, eye_total), eye_draws) = run(false);
        let ((mv_cpu, mv_total), mv_draws) = run(true);
        eprintln!(
            "water={water} 1x={one_sample} staged={staged} {}x{} per eye: per-eye {eye_draws} draws, {eye_cpu:.2} ms CPU \
             ({eye_total:.2} ms with GPU); multiview {mv_draws} draws, {mv_cpu:.2} ms CPU ({mv_total:.2} ms with GPU)",
            size.0, size.1
        );
    }
}

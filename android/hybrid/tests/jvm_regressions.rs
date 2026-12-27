//! The hybrid JVM check compiles the full host and its stubs against Android 36.
//! The app file reader needs only the JDK and Kotlin.

#[path = "jvm/audio_host.rs"]
mod audio_host;
#[path = "jvm/bound_shapes.rs"]
mod bound_shapes;
#[path = "jvm/host_classes.rs"]
mod host_classes;
#[path = "jvm/plain_video.rs"]
mod plain_video;
#[path = "jvm/provider.rs"]
mod provider;
#[path = "jvm/tools.rs"]
mod tools;

#[cfg(all(exact_native, exact_android_placement))]
#[path = "../../../engine/core-engine/tests/scroll_placement/shown.rs"]
mod shown;

#[cfg(any(exact_orientationlock, all(exact_android_share, exact_android_haptics)))]
mod wire;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "jvm/links.rs"]
mod links;

#[path = "jvm/app_files.rs"]
mod app_files;
#[path = "jvm/app_http.rs"]
mod app_http;
#[path = "jvm/app_surface.rs"]
mod app_surface;
#[path = "jvm/event_streams.rs"]
mod event_streams;
#[path = "jvm/kept_secrets.rs"]
mod kept_secrets;
#[cfg(exact_orientationlock)]
#[path = "jvm/orientation.rs"]
mod orientation;
#[path = "jvm/pan.rs"]
mod pan;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root")
}

fn collect_files(dir: &Path, ext: &str, exclude_suffix: Option<&str>, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|d| d.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_files(&path, ext, exclude_suffix, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some(ext) {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if exclude_suffix.is_none_or(|suf| !name.ends_with(suf)) {
                out.push(path);
            }
        }
    }
}

/// Android sends the `Host` that a client sets. A JVM does so only with this switch.
const SEND_HOST: &str = "-Dsun.net.http.allowRestrictedHeaders=true";

fn run_checked(cmd: &mut Command, label: &str) -> String {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn {label}: {e}"));
    let stdout = tools::diagnostic(&out.stdout);
    let stderr = tools::diagnostic(&out.stderr);
    assert!(
        out.status.success(),
        "{label} failed ({}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );
    stdout
}

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn native_event_tags<const N: usize>(names: [&str; N]) -> [u64; N] {
    let scene: serde_json::Value =
        serde_json::from_str(include_str!("../../../scene/tables/scene.json")).unwrap();
    let events = scene["native_events"].as_array().unwrap();
    names.map(|name| {
        events
            .iter()
            .find(|row| row[0] == name)
            .unwrap_or_else(|| panic!("missing native event {name}"))[1]
            .as_u64()
            .unwrap()
    })
}

#[test]
#[ignore = "compiles Android hybrid Kotlin host against android-36/android.jar and runs AndroidHybridRegressionTest on the JVM"]
fn android_hybrid_kotlin_compiles_full_and_stub_and_passes_jvm_regressions() {
    let jdk = tools::Jdk::resolve(&["java", "javac"]);
    let android_jar = tools::android_jar(36, false);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);

    let root = repo_root();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage = TempDir(
        std::env::temp_dir().join(format!("exact-android-jvm-{}-{nanos}", std::process::id())),
    );
    let shell_classes = stage.0.join("shell-classes");
    let stub_android_classes = stage.0.join("stub-android-classes");
    let full_classes = stage.0.join("full-classes");
    let stub_classes = stage.0.join("stub-classes");
    let stub_video_classes = stage.0.join("stub-video-classes");
    for d in [
        &shell_classes,
        &stub_android_classes,
        &full_classes,
        &stub_classes,
        &stub_video_classes,
    ] {
        fs::create_dir_all(d).unwrap();
    }

    let mut shell_java = Vec::new();
    collect_files(
        &root.join("android/shell/java"),
        "java",
        None,
        &mut shell_java,
    );
    collect_files(
        &root.join("android/hybrid/tests/jvm/webkit_stubs"),
        "java",
        None,
        &mut shell_java,
    );
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&shell_classes)
            .args(&shell_java),
        "javac android/shell/java",
    );

    let mut jvm_stubs = Vec::new();
    collect_files(
        &root.join("android/hybrid/tests/jvm/stubs"),
        "java",
        None,
        &mut jvm_stubs,
    );
    collect_files(
        &root.join("android/hybrid/tests/jvm/image_stubs"),
        "java",
        None,
        &mut jvm_stubs,
    );
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&stub_android_classes)
            .args(&jvm_stubs),
        "javac jvm stubs",
    );

    let mut full_kt = Vec::new();
    collect_files(
        &root.join("android/hybrid/app/src/main/java"),
        "kt",
        Some("Stub.kt"),
        &mut full_kt,
    );
    // tests/updates.rs compiles the host with updates.
    full_kt.retain(|path| !path.parent().is_some_and(|dir| dir.ends_with("delivery")));
    full_kt.retain(|p| !p.ends_with("RustSources.kt"));
    // An app has the host of a world or the one of its own surfaces.
    full_kt.retain(|p| {
        !p.ends_with("world/ExactSurfaceHost.kt") && !p.ends_with("world/SurfaceNative.kt")
    });
    // An app without inline atoms has the first of these two files.
    full_kt.retain(|p| !p.ends_with("atoms/MarkdownLabels.kt"));
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/RustSourcesStub.kt"));
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/DeliveryStub.kt"));
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/ExactProtocolStub.kt"));
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/ExactControlsStub.kt"));
    full_kt.push(root.join("modules/packages/clipboard/android/ClipboardText.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/AndroidHybridRegressionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SceneDecodingTests.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SoundSession.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/HttpTransportTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/AppHttpRequestTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/PressAndPriorityTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/OwnerSettleWaitersTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SplashExitTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/NativePressTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/url/Grants.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/capture/CaptureGrants.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GeometryProjectionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FieldGeometryTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/MotionPositionsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/StillUpdateTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GrowingFieldTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/CaretTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/HitSlopTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ListRevealsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ScrollSnapTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/WheelScrollTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/Wave3AccessibilityTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/DatePickerTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SelectMenuTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/OptionMenusTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/TogglesTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SliderTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/TextSelectionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ContextPressTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/PointerInputTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GlyphBackgroundTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/BackdropBlurTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageEventsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FontWeightAxisTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FrameDocumentTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FrameTabsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/VideoCanvasTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/StackedVideoTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ListPlacementTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/WallClockTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/VideoControlsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/DialogSheetTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GradientCanvasTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/BoundShapesTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/LayoutPanTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/AtomsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/FieldDecorationsTest.kt"));
    let full_cp = std::env::join_paths([&android_jar, &shell_classes, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&full_cp)
            .args(&full_kt)
            .arg("-d")
            .arg(&full_classes),
        "kotlinc full + AndroidHybridRegressionTest",
    );
    let host = root.join("android/hybrid/app/src/main/java/exact/android");
    let surface_classes = stage.0.join("surface-classes");
    let mut surfaces = full_kt
        .iter()
        .filter(|file| {
            file.starts_with(root.join("android/hybrid/app"))
                && !file.ends_with("world/ExactWorldHost.kt")
                && !file.ends_with("ExactWorldPostQueue.kt")
                && !file.ends_with("atoms/Atoms.kt")
                && !file.ends_with("atoms/FieldAtoms.kt")
                && !file.ends_with("text/TextDecoration.kt")
        })
        .cloned()
        .collect::<Vec<_>>();
    surfaces.extend([
        host.join("world/ExactSurfaceHost.kt"),
        host.join("world/SurfaceNative.kt"),
        host.join("atoms/MarkdownLabels.kt"),
        host.join("TextDecorationStub.kt"),
        root.join("android/hybrid/tests/jvm/MarkdownLabelsTest.kt"),
    ]);
    surfaces.push(root.join("android/hybrid/tests/jvm/SoundSession.kt"));
    surfaces.push(root.join("modules/packages/clipboard/android/ClipboardText.kt"));
    surfaces.push(root.join("android/hybrid/tests/jvm/url/Grants.kt"));
    surfaces.push(root.join("android/hybrid/tests/jvm/capture/CaptureGrants.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&full_cp)
            .args(&surfaces)
            .arg("-d")
            .arg(&surface_classes),
        "kotlinc the activity with the host of an app's own surfaces",
    );

    // Run the compiled controller and canvas with framework, image and JNI stand-ins.
    let gesture_classes = stage.0.join("gesture-classes");
    let mut gestures = vec![root.join("android/hybrid/tests/jvm/GestureHandoffTest.java")];
    collect_files(
        &root.join("android/hybrid/tests/jvm/nv_stubs"),
        "java",
        None,
        &mut gestures,
    );
    collect_files(
        &root.join("android/hybrid/tests/jvm/stubs/android/text/style"),
        "java",
        None,
        &mut gestures,
    );
    gestures.extend(
        [
            "android/graphics/Bitmap",
            "android/graphics/BitmapShader",
            "android/graphics/Matrix",
            "android/graphics/Shader",
            "android/graphics/Typeface",
            "android/os/Handler",
            "android/os/LocaleList",
            "android/os/Looper",
            "android/widget/OverScroller",
            "org/json/JSONArray",
        ]
        .map(|name| root.join(format!("android/hybrid/tests/jvm/stubs/{name}.java"))),
    );
    gestures.push(root.join("android/hybrid/tests/jvm/AtomCanvasTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/LineRoomTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/FadedHolesTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ImageFitTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PixelGridTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/MediaEdgesTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/FrameFitTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/MovingPanelTest.java"));
    gestures.push(
        root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/images/ImageStore.java"),
    );
    collect_files(
        &root.join("android/hybrid/tests/jvm/gesture_stubs/android"),
        "java",
        None,
        &mut gestures,
    );
    gestures.push(root.join("android/hybrid/tests/jvm/flight/LayoutNative.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/KeyboardDismissalTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ScrollDragsTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/SnapChangesTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PinchTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/InterruptedScrollTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/RevealResultsTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PullRefreshTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/TileReorderTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ExitMotionTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/SlidingPagesTest.java"));
    gestures
        .push(root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/ExitNative.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ScrollClipTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/ScrollZoomTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/KeySurfaceTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasDragTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasHandoffTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasContactTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/KneePressTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PressFeedbackTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/KeyframesTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PhotoTimingTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/HoverLookTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasCaptureTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/WindowBarsTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/DisplayCornerTest.java"));
    gestures
        .push(root.join("android/hybrid/tests/jvm/gesture_stubs/exact/android/CornerNative.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/DialogBackdropTest.java"));
    let gesture_cp =
        std::env::join_paths([&full_classes, &android_jar, &shell_classes, &stdlib]).unwrap();
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&gesture_cp)
            .arg("-d")
            .arg(&gesture_classes)
            .args(&gestures),
        "javac GestureHandoffTest",
    );
    let gesture_run_cp = std::env::join_paths([
        &gesture_classes,
        &full_classes,
        &android_jar,
        &shell_classes,
        &stdlib,
    ])
    .unwrap();
    let markdown_cp = [
        &gesture_classes,
        &stub_android_classes,
        &surface_classes,
        &android_jar,
        &stdlib,
    ];
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths(markdown_cp).unwrap())
            .arg("exact.android.MarkdownLabelsTest"),
        "java MarkdownLabelsTest",
    );
    run_checked(
        // Compiled code keeps the first `SDK_INT` as a constant, and `SdkLevel` could not change it.
        jdk.command("java")
            .args(["-Xint", "-cp"])
            .arg(&gesture_run_cp)
            .arg("exact.android.GestureHandoffTest"),
        "java GestureHandoffTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.StillUpdateTest"),
        "java StillUpdateTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.OptionMenusTest"),
        "java OptionMenusTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.ImageFitTest"),
        "java ImageFitTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.LineRoomTest"),
        "java LineRoomTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.PixelGridTest"),
        "java PixelGridTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.AtomCanvasTest")
            .args(native_event_tags(["atom-press"]).map(|n| n.to_string())),
        "java AtomCanvasTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.CanvasCaptureTest")
            .args(native_event_tags(["capture"]).map(|n| n.to_string())),
        "java CanvasCaptureTest",
    );

    #[cfg(all(exact_native, exact_android_placement))]
    shown::exercise(
        jdk.command("java")
            .arg("-cp")
            .arg(&gesture_run_cp)
            .arg("exact.android.CanvasHandoffTest"),
    );

    let mut stub_kt = Vec::new();
    for entry in fs::read_dir(root.join("android/hybrid/app/src/main/java/exact/android")).unwrap()
    {
        let p = entry.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) == Some("kt") {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !matches!(
                name,
                "Tier2Shaper.kt" | "InputEditText.kt" | "GestureController.kt"
            ) {
                stub_kt.push(p);
            }
        } else if p.is_dir() {
            let mut sub = Vec::new();
            collect_files(&p, "kt", None, &mut sub);
            stub_kt.extend(sub.into_iter().filter(|f| {
                f.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
                    n.ends_with("Stub.kt")
                        && !matches!(
                            n,
                            "ExactVideoControlsStub.kt"
                                | "PlaybackServiceStub.kt"
                                | "ImageDataStub.kt"
                                // It needs the page of an iframe.
                                | "FrameTabsStub.kt"
                                // It stands in for a part of EventStreams.kt.
                                | "SocketStreamStub.kt"
                                // Only a linear gradient needs the alias for its single ramp.
                                | "BackgroundLayersStub.kt"
                                // They stand in for parts of SelectMenu.kt.
                                | "OptionGroupsStub.kt"
                                | "OptionLinesStub.kt"
                        )
                })
            }));
        }
    }
    stub_kt.sort();
    let stub_cp = std::env::join_paths([&android_jar, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&stub_kt)
            .arg("-d")
            .arg(&stub_classes),
        "kotlinc core stub variant",
    );

    // An app with gestures and no grid of tiles links the full controller, and D8 gets no
    // TileReorderStubKt.
    let controller_classes = stage.0.join("controller-classes");
    let controller_cp = std::env::join_paths([&stub_classes, &android_jar, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&controller_cp)
            .arg(format!("-Xfriend-paths={}", stub_classes.display()))
            .arg(root.join("android/hybrid/app/src/main/java/exact/android/GestureController.kt"))
            .arg("-d")
            .arg(&controller_classes),
        "kotlinc GestureController with stubs",
    );
    let controller =
        fs::read(controller_classes.join("exact/android/GestureController.class")).unwrap();
    // The length before the name tells a class reference from the source map of an inlined call.
    let stub = b"\0\x1fexact/android/TileReorderStubKt";
    assert!(!controller.windows(stub.len()).any(|w| w == stub));

    // Compile behavioral plain-app tests against `stub_classes` (`EXACT_NATIVE_VIEWS_ENABLED = false`),
    // then delete the inline-only stub facade class (mirroring `build.sh`) BEFORE executing on `java`
    // to prove zero runtime references to `ExactNativeViewHostStubKt` (no `NoClassDefFoundError` on D8)
    // alongside plain-app occlusion/hit-test/video parity.
    let plain_test_src = stage.0.join("PlainStubParityTest.kt");
    fs::write(
        &plain_test_src,
        r#"package exact.android

import android.view.View

object PlainStubParityTest {
    @JvmStatic
    fun main(args: Array<String>) {
        check(!ROOT_SETTINGS)
        check(!LAYOUT_PANS)
        check(!EXACT_NATIVE_VIEWS_ENABLED) { "stub build must compile with EXACT_NATIVE_VIEWS_ENABLED=false" }
        check(!EXACT_FIELD_SIZING_ENABLED) { "stub build must compile with EXACT_FIELD_SIZING_ENABLED=false" }
        check(!EXACT_HOLES_ENABLED) { "an app without video or native views has nothing behind its canvas" }
        check(!MATERIAL_BACKDROPS)
        check(!EXACT_PAGE)
        check(!EXACT_WALL_CLOCK) { "stub build must compile with EXACT_WALL_CLOCK=false" }
        check(!SCROLL_SNAP && !PULL_REFRESH && !TILE_REORDER && !SCROLL_ZOOM)
        check(!LIST_REVEALS && !FIELD_COMMANDS && !DISCLOSURES)
        check(!CANVAS_SCROLL)
        val measurer = TextMeasurer(1f)
        val price = SceneNode(1).apply { kind = KIND_TEXT }
        val plain = measurer.drawPaintFor(price, -1)
        price.textFlags = 12
        check(measurer.drawPaintFor(price, -1) === plain)
        check(!plain.isStrikeThruText && !plain.isUnderlineText)
        // A label keeps no language that its app does not declare.
        val bases = generateSequence<Class<*>>(SceneNode::class.java) { it.superclass }
        check(bases.none { type -> type.declaredFields.any { it.name == "language" } })
        check(TextMeasurer::class.java.superclass == Any::class.java)
        val s = SceneState()
        val empty = java.nio.ByteBuffer.allocate(45).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        check(s.applyDelta(empty.putLong(1L).putInt(1).put(1.toByte()).array()) == null)
        val leaving = java.nio.ByteBuffer.allocate(45).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        leaving.putLong(2L).putInt(1).put(3.toByte())
        check(runCatching { s.applyDelta(leaving.array()) }.isFailure) { "an exit in an app without exits" }
        val rail = SceneNode(4).apply {
            width = 240f
            contentWidth = 720f
            scrollX = 156f
        }
        val scroller = android.widget.OverScroller(null)
        check(!scroller.releaseScroll(s, rail, true, 0f, 50, 1f))
        check(scroller.releaseScroll(s, rail, true, 400f, 50, 1f) && scroller.finalX == 256)
        // A plain canvas defers quiet samples without allocating a pending map.
        rail.flags = FLAG_SCROLLS or FLAG_DIALOG_ROOT
        rail.height = 60f
        rail.scrollFlags = 2
        rail.quietLo = 0f
        rail.quietHi = 240f
        val sheet = SceneState().apply { nodes[rail.id] = rail }
        val sent = mutableListOf<Float>()
        val queue = CanvasScrollReports(sheet) { _, x -> sent.add(x) }
        queue.queueWrites(rail.id)
        queue.offer(rail, force = false)
        rail.opacity = 0f
        queue.flush(rail.id)
        check(sent.isEmpty()) { "the hidden rail settled in a plain canvas" }
        rail.opacity = 0.5f
        queue.offer(rail, force = false)
        queue.flush(rail.id)
        check(sent == listOf(156f)) { "the visible sheet lost its own rail" }
        val p = SceneNode(1).apply {
            kind = KIND_BOX
            width = 200f
            height = 200f
            opacity = 0.5f
            children = intArrayOf(2, 3)
        }
        val vid = SceneNode(2).apply {
            parentId = 1
            kind = KIND_VIDEO
            width = 100f
            height = 100f
        }
        val roundedCover = SceneNode(3).apply {
            parentId = 1
            kind = KIND_BOX
            width = 100f
            height = 100f
            bgColor = 0xFFFF0000.toInt()
            radiusTL = 24f
            radiusTR = 24f
            radiusBR = 24f
            radiusBL = 24f
        }
        s.nodes[1] = p
        s.nodes[2] = vid
        s.nodes[3] = roundedCover
        s.roots = intArrayOf(1)
        // Plain video app keeps accumulated parentAlpha occlusion so rounded cover inside a 0.5 group never retires visible video.
        check(!s.coveredByLaterSibling(2, 0f, 0f, 100f, 100f, strictOpaqueUnrounded = EXACT_NATIVE_VIEWS_ENABLED)) {
            "plain stub build must not retire video under rounded cover inside translucent group"
        }
        check(!s.isOverflowAncestor(1)) { "plain stub build disables overflow ancestry" }
        check(!s.gradients.hasGradient(1) && !s.gradients.isOpaque(1)) { "plain stub build disables gradients" }
        val btn = SceneNode(4).apply {
            parentId = 1
            kind = KIND_BUTTON
            x = 120f
            y = 10f
            width = 60f
            height = 40f
            flags = FLAG_PRESSABLE
            label = "Tap"
        }
        s.nodes[4] = btn
        p.children = intArrayOf(2, 3, 4)
        check(hitTestScene(s, 0, { null }, 150f, 30f).pressableId == 4) { "plain stub hitTest hits button" }
        check(CanvasAccessibility.hitVirtualAt(s, 150f, 30f, 200f, 200f) == 4) { "plain stub TalkBack hitVirtualAt hits button" }
        check(CanvasAccessibility.hitVirtualAt(s, 50f, 50f, 200f, 200f) == View.NO_ID) { "plain stub TalkBack hitVirtualAt returns NO_ID on non-exposable box" }
        // Plain stub build preserves baseline zero-size occlusion stop.
        val sZero = SceneState()
        sZero.nodes[1] = SceneNode(1).apply {
            kind = KIND_BOX
            width = 200f
            height = 200f
            children = intArrayOf(2, 3)
        }
        sZero.nodes[2] = SceneNode(2).apply {
            parentId = 1
            kind = KIND_BOX
            width = 80f
            height = 80f
        }
        sZero.nodes[3] = SceneNode(3).apply {
            parentId = 1
            kind = KIND_BOX
            width = 0f
            height = 0f
            children = intArrayOf(4)
        }
        sZero.nodes[4] = SceneNode(4).apply {
            parentId = 3
            kind = KIND_BOX
            width = 80f
            height = 80f
            bgColor = 0xFF000000.toInt()
        }
        sZero.roots = intArrayOf(1)
        check(!sZero.coveredByLaterSibling(2, 0f, 0f, 80f, 80f)) {
            "plain stub build keeps baseline zero-size occlusion early exit"
        }
        val parentBox = SceneNode(10).apply {
            kind = KIND_BOX
            width = 100f
            height = 100f
            children = intArrayOf(11)
        }
        val opaqueChild = SceneNode(11).apply {
            parentId = 10
            kind = KIND_BOX
            width = 100f
            height = 100f
            bgColor = 0xFF000000.toInt()
        }
        val sOcc = SceneState().apply {
            nodes[10] = parentBox
            nodes[11] = opaqueChild
            roots = intArrayOf(10)
        }
        check(isNodeOccludedByOpaqueChild(sOcc, parentBox, false, 0, false) {
            error("plain canvas requested a child transform")
        })
        println("PlainStubParityTest passed")
    }
}
"#,
    )
    .unwrap();
    let plain_test_classes = stage.0.join("plain-test-classes");
    fs::create_dir_all(&plain_test_classes).unwrap();
    let plain_compile_cp = std::env::join_paths([&stub_classes, &android_jar, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&plain_compile_cp)
            .arg(format!("-Xfriend-paths={}", stub_classes.display()))
            .arg(&plain_test_src)
            .arg(root.join("android/hybrid/app/src/main/java/exact/android/scroll/ScrollDrags.kt"))
            .arg(root.join("android/hybrid/app/src/main/java/exact/android/fields/FocusPairs.kt"))
            .arg("-d")
            .arg(&plain_test_classes),
        "kotlinc PlainStubParityTest against stub_classes",
    );
    // An app that hears drags need not place its lists. Its package has no placement classes.
    let drags = fs::read(plain_test_classes.join("exact/android/ScrollDrags.class")).unwrap();
    let placement = b"exact/android/PlacementStub";
    assert!(!drags.windows(placement.len()).any(|w| w == placement));
    // Nor need an app that names the other element of a focus move take keys outside its fields.
    let pairs = fs::read(plain_test_classes.join("exact/android/FocusPairs.class")).unwrap();
    let keys = b"\0\x1eexact/android/KeySurfaceStubKt";
    assert!(!pairs.windows(keys.len()).any(|w| w == keys));
    let android = stub_classes.join("exact/android");
    let compile_only = include_str!("../compile/compile-only.txt");
    // Keep the scan independent. Adding a class to the packaging list must
    // never exempt it from the bytecode checks below.
    for file in [
        "AccessSetsStubKt.class",
        "AppSchemeStubKt.class",
        "AtomsStubKt.class",
        "BorderPatternStubKt.class",
        "BoxShadowStubKt.class",
        "ButtonValueStubKt.class",
        "CaretStubKt.class",
        "ChildOrderStubKt.class",
        "CompositionStubKt.class",
        "ContextPressStubKt.class",
        "InterestStubKt.class",
        "DescriptionStubKt.class",
        "DialPaintsStubKt.class",
        "DialogBackdropStubKt.class",
        "DisclosureStubKt.class",
        "DisplayCornerStubKt.class",
        "ElementActionsStubKt.class",
        "EventFactsStubKt.class",
        "EventStreamsStubKt.class",
        "ExactControlsStubKt.class",
        "ExactWorldHostStubKt.class",
        "ExactDynamicPaletteStubKt.class",
        "ExactExternalLinkStubKt.class",
        "ExactGradientsStubKt.class",
        "ExactPickerHostStubKt.class",
        "ExitMotionStub.class",
        "ExitMotionStubKt.class",
        "FieldCommandsStubKt.class",
        "FieldDecorationsStubKt.class",
        "FieldSchemeStubKt.class",
        "FocusPairsStubKt.class",
        "FocusStopsStubKt.class",
        "HapticsStubKt.class",
        "HitSlopStubKt.class",
        "HoverLookStubKt.class",
        "ImageBlurStubKt.class",
        "KeySurfaceStubKt.class",
        "KeyframesStubKt.class",
        "LaunchingApplicationStubKt.class",
        "LineRoomStubKt.class",
        "ListRevealsStubKt.class",
        "MaterialBackdropStubKt.class",
        "NodeViewsStubKt.class",
        "OpenUrlStubKt.class",
        "PointerInputStubKt.class",
        "PressDetailStubKt.class",
        "PressFeedbackStubKt.class",
        "ProgressStubKt.class",
        "PullRefreshStubKt.class",
        "RevealResultsStubKt.class",
        "RoundedClipsStubKt.class",
        "SceneOverflowStubKt.class",
        "ScrollClipStubKt.class",
        "ScrollDragsStubKt.class",
        "ScrollSnapStubKt.class",
        "ScrollZoomStubKt.class",
        "SwipeRowsStubKt.class",
        "SelectMenuStubKt.class",
        "SelectionEventsStubKt.class",
        "SettingsStubKt.class",
        "ShapedSelectionStubKt.class",
        "ShareStubKt.class",
        "SharedElementsStub.class",
        "SharedElementsStubKt.class",
        "ShortcutsStubKt.class",
        "SliderStubKt.class",
        "SnapChangesStubKt.class",
        "PinchesStubKt.class",
        "SpinbuttonStubKt.class",
        "StateWordsStubKt.class",
        "StatusBarStubKt.class",
        "TextDecorationStubKt.class",
        "TextGroupsStubKt.class",
        "TextLanguageStubKt.class",
        "TextSelectionStubKt.class",
        "TimePickerStubKt.class",
        "TogglesStubKt.class",
        "WheelScrollStubKt.class",
    ] {
        assert!(compile_only.lines().any(|name| name == file), "{file}");
        fs::remove_file(android.join(file)).unwrap();
    }
    for file in [
        "PlacementStubKt.class",
        "PlacementStub.class",
        "PlacementNative.class",
        "ExactFrameHostStubKt.class",
        "ExactFrameHost.class",
        "SceneCommandsKt.class",
    ] {
        fs::remove_file(android.join(file)).unwrap();
    }
    assert!(!android.join("TextureHolder.class").exists());
    assert!(!android.join("TextureHolderKt.class").exists());
    assert!(!android.join("CompositionNative.class").exists());
    assert!(!android.join("SettingsNative.class").exists());
    // D8 keeps unused methods and the callbacks Kotlin generates for them.
    let mut keyboard_callers = Vec::new();
    for entry in fs::read_dir(&android).unwrap() {
        let file = entry.unwrap().path();
        if file.extension().is_some_and(|ext| ext == "class") {
            let bytes = fs::read(&file).unwrap();
            let contains = |name: &str| bytes.windows(name.len()).any(|w| w == name.as_bytes());
            if contains("showSoftInput") {
                keyboard_callers.push(file.clone());
            }
            for name in [
                "readSceneCommands",
                "applyFieldCommand",
                "focusCommand",
                "getTextCursorDrawable",
                "nativeCursorFilter",
                "getTextSelectHandle",
                "syncSelection",
                "fieldTheme",
                "ExactFrameHost",
                "FieldSchemeStubKt",
                "caretColor",
                "ProgressStubKt",
                "drawProgress",
                "ProgressKt",
                "prepareRings",
                "trackRing",
                "TogglesStubKt",
                "KeySurfaceStubKt",
                "FocusStopsStubKt",
                "ShortcutsStubKt",
                "pressShortcut",
                "takesKeys",
                "isToggle",
                "pressToggle",
                "trackToggle",
                "SliderStubKt",
                "TextGroupsStubKt",
                "TextSelectionStubKt",
                "ShapedSelectionStubKt",
                "SelectionEventsStubKt",
                "ContextPressStubKt",
                "PointerInputStubKt",
                "startActionMode",
                "setOnKeyListener",
                "setSystemGestureExclusionRects",
                "ExactGradientsStubKt",
                "StatusBarStubKt",
                "CornerNative",
                "getRoundedCorner",
                "BorderPatternStubKt",
                "BoxShadowStubKt",
                "ImageBlurStubKt",
                "HitSlopStubKt",
                "ElementActionsStubKt",
                "AccessSetsStubKt",
                "ButtonValueStubKt",
                "InterestStubKt",
                "DescriptionStubKt",
                "SharedElementsStub",
                "ExitMotionStub",
                "NodeViewsStubKt",
                "SpinbuttonStubKt",
                "StateWordsStubKt",
                "android/widget/CompoundButton",
                "android/widget/CheckBox",
                "PressFeedbackStubKt",
                "KeyframesStubKt",
                "HoverLookStubKt",
                "\0\u{22}exact/android/DialogBackdropStubKt",
                "ScrollDragsStubKt",
                "SwipeRowsStubKt",
                "SnapChangesStubKt",
                "PinchesStubKt",
                "FieldCommandsStubKt",
                "CompositionStubKt",
                "CompositionNative",
                "sampleComposition",
                "beforeComposition",
                "startComposition",
                "ListRevealsStubKt",
                "MaterialBackdropStubKt",
                "RoundedClipsStubKt",
                "outsideRoundedClip",
                "clipRadii",
                "exact/android/SceneNodes",
                "TRACK_OVERFLOW",
                "SceneOverflowStubKt",
                "SceneOverflowIndex",
                // Kotlin keeps the inline stub file name in its source map.
                // Only a class reference has the name's length before it.
                "\0\u{19}exact/android/AtomsStubKt",
                "\0\u{1e}exact/android/ScrollClipStubKt",
                "\0\u{21}exact/android/DisplayCornerStubKt",
                "\0\u{1e}exact/android/FocusPairsStubKt",
                "\0\u{1e}exact/android/EventFactsStubKt",
                // An inlined call leaves its name inside a longer one.
                "\0\u{b}takePalette",
                "\0\u{b}bootSession",
                "dispatchWheel",
                "holdForWheel",
                "getScaledVerticalScrollFactor",
                "windowedScroll",
                "ExactControlsStubKt",
                "nativeControl",
                "NativeControl",
                "tabBar",
                "indexControl",
            ] {
                assert!(!contains(name), "plain host retained {name} in {file:?}");
            }
        }
    }
    assert_eq!(
        keyboard_callers.len(),
        1,
        "only autofocus should show the keyboard in a plain host: {keyboard_callers:?}"
    );
    host_classes::check(&jdk, &full_classes, &stub_classes);
    let native_stub = android.join("ExactNativeViewHostStubKt.class");
    if native_stub.try_exists().unwrap() {
        fs::remove_file(native_stub).unwrap();
    }
    let image_classes = stage.0.join("image-classes");
    let java = root.join("android/hybrid/app/src/main/java/exact/android");
    let keys_classes = stage.0.join("keys-classes");
    let mut keys_kt = stub_kt.clone();
    keys_kt.retain(|p| !p.ends_with("KeySurfaceStub.kt") && !p.ends_with("FocusStopsStub.kt"));
    for source in ["KeySurface.kt", "FocusStops.kt", "KeyNames.kt"] {
        keys_kt.push(java.join("keyboard").join(source));
    }
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&keys_kt)
            .arg("-d")
            .arg(&keys_classes),
        "kotlinc keyboard without sliders",
    );
    let focus = run_checked(
        jdk.command("javap")
            .args(["-p", "-c"])
            .arg(keys_classes.join("exact/android/FocusStops.class")),
        "javap FocusStops",
    );
    assert!(!focus.contains("SliderStubKt."));
    assert!(!focus.contains("ChildOrderStubKt."));

    let mut image_kt = stub_kt.clone();
    image_kt.retain(|p| !p.ends_with("ImageStoreStub.kt") && !p.ends_with("ExactSymbolStub.kt"));
    image_kt.push(java.join("symbols/ExactSymbolRenderer.kt"));
    image_kt.retain(|p| {
        !p.ends_with("ExactTransformsStub.kt") && !p.ends_with("VirtualHitTestStub.kt")
    });
    image_kt.push(java.join("transforms/ExactTransforms.kt"));
    image_kt.push(java.join("geometry/VirtualHitTest.kt"));
    image_kt.push(java.join("images/AppFiles.kt"));
    image_kt.push(java.join("images/AppImages.kt"));
    image_kt.retain(|p| !p.ends_with("ImageSizesStub.kt"));
    // This app reads the clock but no UTC offset.
    image_kt.retain(|p| !p.ends_with("ExactWallClockStub.kt"));
    image_kt.push(java.join("clock/ExactWallClock.kt"));
    image_kt.push(java.join("images/ImageSizes.kt"));
    image_kt.push(java.join("images/ImageShrink.kt"));
    image_kt.push(java.join("images/ImageStore.kt"));
    image_kt.push(java.join("images/stubs/ImageDataStub.kt"));
    image_kt.push(java.join("images/ImageDiskCache.kt"));
    image_kt.push(root.join("android/hybrid/compile/ImageResultsStub.kt"));
    image_kt.push(root.join("android/hybrid/tests/jvm/ImageSizesTest.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&image_kt)
            .arg("-d")
            .arg(&image_classes),
        "kotlinc images without handlers",
    );
    for stub in ["ImageResultsStubKt", "ImageDataStubKt"] {
        fs::remove_file(image_classes.join(format!("exact/android/images/{stub}.class"))).unwrap();
    }
    let clock = run_checked(
        jdk.command("javap")
            .args(["-p", "-c"])
            .arg(image_classes.join("exact/android/ExactWallClock.class")),
        "javap ExactWallClock",
    );
    for absent in ["OffsetWake", "Offset(", "WallClockSnapshot.copy"] {
        assert!(!clock.contains(absent), "{absent} in {clock}");
    }
    let image_cp =
        std::env::join_paths([&stub_android_classes, &image_classes, &android_jar, &stdlib])
            .unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(image_cp)
            .arg("exact.android.ImageSizesTest"),
        "java ImageSizesTest (images without handlers)",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(
                std::env::join_paths([&gesture_classes, &image_classes, &android_jar, &stdlib])
                    .unwrap(),
            )
            .arg("exact.android.CanvasHandoffTest$TurnedBox"),
        "java turned box without gestures",
    );
    for classes in [&stub_classes, &image_classes] {
        for file in ["ImageEventsStubKt.class", "LayoutPanStubKt.class"] {
            assert!(compile_only.lines().any(|name| name == file), "{file}");
            fs::remove_file(classes.join("exact/android").join(file)).unwrap();
        }
        let code = run_checked(
            jdk.command("javap")
                .args(["-p", "-c", "-s", "-classpath"])
                .arg(classes)
                .args([
                    "exact.android.ExactActivity",
                    "exact.android.ExactCanvasView",
                    "exact.android.FieldScrollLayout",
                    "exact.android.FieldScrollLayout$Contact",
                    "exact.android.GestureController",
                    "exact.android.CanvasHitResult",
                    "exact.android.CanvasHitTestKt",
                    "exact.android.SceneState",
                    "exact.android.SceneMetadataKt",
                ]),
            "javap on the listener-free host",
        );
        for helper in [
            "GestureController.setOnTransformUpdated",
            "ExactFieldHost.syncTransforms",
            "beginSnap",
            "cancelSnapSettle",
            "OverScroller.forceFinished",
            "LayoutPanStubKt",
            "beginLayoutPan",
            "startPanVelocity",
            "rememberPanDown",
            "discardPans",
            "continueLayoutPan",
            "cancelLayoutPan",
            "interruptPan",
            "retireChangedPan",
            "finishInterruptedPan",
            "refreshLayoutPans",
            "includePan",
            "keepPanStart",
            "choosePan",
        ] {
            assert!(!code.contains(helper), "listener-free host kept {helper}");
        }
        let mut plain_classes = Vec::new();
        collect_files(classes, "class", None, &mut plain_classes);
        for class in plain_classes {
            let bytes = fs::read(&class).unwrap();
            for absent in [
                "ImageEventsStubKt",
                "ImageResultsStubKt",
                "ImageDataStubKt",
                "ImageDataKt",
                "data:image/png;base64,",
                "ImageResults",
                "ImageRequest",
                "bindImageEvents",
            ] {
                assert!(
                    !bytes.windows(absent.len()).any(|s| s == absent.as_bytes()),
                    "plain app references {absent} in {class:?}"
                );
            }
        }
    }
    // Run with the same classes as the plain host archive.
    for file in compile_only.lines().chain([
        "images/ImageSizesStubKt.class",
        "images/ImageSizesStub.class",
    ]) {
        let path = android.join(file);
        if path.try_exists().unwrap() {
            fs::remove_file(path).unwrap();
        }
    }
    let plain_gesture_cp =
        std::env::join_paths([&gesture_classes, &stub_classes, &android_jar, &stdlib]).unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&plain_gesture_cp)
            .arg("exact.android.CanvasHandoffTest$PlainFling"),
        "java CanvasHandoffTest without list placement",
    );
    let panel_classes = stage.0.join("panel-classes");
    let mut panel_kt = stub_kt.clone();
    panel_kt.retain(|p| !p.ends_with("LayoutMotionStub.kt") && !p.ends_with("GrowingFieldStub.kt"));
    panel_kt.retain(|p| !p.ends_with("RustSourcesStub.kt"));
    panel_kt.push(java.join("sources/RustSources.kt"));
    panel_kt.push(java.join("layout/LayoutMotion.kt"));
    panel_kt.push(java.join("fields/GrowingField.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&panel_kt)
            .arg("-d")
            .arg(&panel_classes),
        "kotlinc layout motion without gestures",
    );
    let linked = run_checked(
        jdk.command("javap")
            .args(["-p", "-c"])
            .arg(panel_classes.join("exact/android/ExactActivity.class"))
            .arg(panel_classes.join("exact/android/ExactIbexBoot.class")),
        "javap linked source launch and wake",
    );
    assert!(linked.contains("RustSources.wake:(JJ)Z"));
    assert!(linked.contains("RustSources.createStandalone:"));
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(
                std::env::join_paths([&gesture_classes, &panel_classes, &android_jar, &stdlib])
                    .unwrap(),
            )
            .arg("exact.android.CanvasHandoffTest$PanelField"),
        "java editor in a moving panel without gestures",
    );
    let press_classes = stage.0.join("press-classes");
    let mut press_kt = stub_kt.clone();
    press_kt
        .retain(|p| !p.ends_with("PressFeedbackStub.kt") && !p.ends_with("GrowingFieldStub.kt"));
    press_kt.push(java.join("press/PressFeedback.kt"));
    press_kt.push(java.join("fields/GrowingField.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&press_kt)
            .arg("-d")
            .arg(&press_classes),
        "kotlinc press feedback without gestures",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(
                std::env::join_paths([&gesture_classes, &press_classes, &android_jar, &stdlib])
                    .unwrap(),
            )
            .arg("exact.android.PressFeedbackTest$Alone"),
        "java press feedback without gestures",
    );
    let plain_run_cp = std::env::join_paths([
        &stub_android_classes,
        &plain_test_classes,
        &stub_classes,
        &android_jar,
        &stdlib,
    ])
    .unwrap();
    let plain_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&plain_run_cp)
            .arg("exact.android.PlainStubParityTest"),
        "java PlainStubParityTest (stub variant with ExactNativeViewHostStubKt.class deleted)",
    );
    assert!(
        plain_stdout.contains("PlainStubParityTest passed"),
        "unexpected PlainStubParityTest output: {plain_stdout}"
    );

    // Compile and run VideoCanvasTest against a plain-video stub variant (real ExactVideoHost.kt +
    // ExactNativeViewHostStub.kt, EXACT_NATIVE_VIEWS_ENABLED = false) with ExactNativeViewHostStubKt.class
    // deleted to prove plain video apps keep full parity and zero native-view runtime dependencies.
    let mut stub_video_kt: Vec<PathBuf> = stub_kt
        .iter()
        .filter(|p| {
            !p.ends_with("ExactVideoHostStub.kt")
                && !p.ends_with("GestureControllerStub.kt")
                && !p.ends_with("ExactTransformsStub.kt")
                && !p.ends_with("MaterialBackdropStub.kt")
        })
        .cloned()
        .collect();
    stub_video_kt.push(
        root.join("android/hybrid/app/src/main/java/exact/android/video/ExactVideoControlsStub.kt"),
    );
    stub_video_kt
        .push(root.join("android/hybrid/app/src/main/java/exact/android/video/VideoGeometry.kt"));
    stub_video_kt
        .push(root.join("android/hybrid/app/src/main/java/exact/android/video/VideoPositions.kt"));
    stub_video_kt
        .push(root.join("android/hybrid/app/src/main/java/exact/android/video/ExactVideoHost.kt"));
    stub_video_kt.push(java.join("media/PlaybackServiceStub.kt"));
    stub_video_kt.push(java.join("media/MediaSource.kt"));
    stub_video_kt.push(java.join("images/AppFiles.kt"));
    stub_video_kt.push(java.join("GestureController.kt"));
    stub_video_kt.push(java.join("transforms/ExactTransforms.kt"));
    stub_video_kt.push(java.join("glass/MaterialBackdrop.kt"));
    stub_video_kt.push(root.join("android/hybrid/tests/jvm/VideoCanvasTest.kt"));
    stub_video_kt.sort();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&stub_video_kt)
            .arg("-d")
            .arg(&stub_video_classes),
        "kotlinc plain-video stub variant + VideoCanvasTest",
    );
    plain_video::check(&jdk, &stub_video_classes);
    let playback_cp =
        std::env::join_paths([&gesture_classes, &stub_video_classes, &android_jar, &stdlib])
            .unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(playback_cp)
            .arg("exact.android.CanvasHandoffTest$StylePlayback"),
        "java StylePlayback with video and no native views",
    );
    let stub_video_run_cp = std::env::join_paths([
        &stub_android_classes,
        &stub_video_classes,
        &android_jar,
        &stdlib,
    ])
    .unwrap();
    let stub_video_stdout = run_checked(
        jdk.command("java").arg("-cp").arg(&stub_video_run_cp).arg("exact.android.VideoCanvasTest"),
        "java VideoCanvasTest (plain-video stub variant with ExactNativeViewHostStubKt.class deleted)",
    );
    assert!(
        stub_video_stdout.contains("VideoCanvasTest: all 10 suites passed"),
        "unexpected plain-video stub VideoCanvasTest output: {stub_video_stdout}"
    );

    let run_cp = std::env::join_paths([
        &stub_android_classes,
        &full_classes,
        &shell_classes,
        &android_jar,
        &stdlib,
    ])
    .unwrap();
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.AndroidHybridRegressionTest")
            .arg(root.join("android/hybrid/app/proguard-rules.pro"))
            .args(native_event_tags(["pan", "pan-release", "pan-cancel"]).map(|n| n.to_string())),
        "java AndroidHybridRegressionTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.AtomsTest")
            .args(native_event_tags(["atom-press"]).map(|n| n.to_string())),
        "java AtomsTest",
    );
    assert!(
        stdout.contains("AndroidHybridRegressionTest passed"),
        "unexpected JVM output: {stdout}"
    );
    for suite in [
        "exact.android.BackdropBlurTest",
        "exact.android.FieldDecorationsTest",
        "exact.android.StackedVideoTest",
        "exact.android.AppHttpRequestTest",
        "exact.android.HttpTransportTest",
        "exact.android.ListPlacementTest",
    ] {
        run_checked(
            jdk.command("java")
                .args([SEND_HOST, "-cp"])
                .arg(&run_cp)
                .arg(suite),
            suite,
        );
    }
    let video_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.VideoCanvasTest"),
        "java VideoCanvasTest",
    );
    assert!(
        video_stdout.contains("VideoCanvasTest: all 10 suites passed"),
        "unexpected VideoCanvasTest output: {video_stdout}"
    );
    let wall_clock_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.WallClockTest"),
        "java WallClockTest",
    );
    assert!(
        wall_clock_stdout.contains("WallClockTest passed"),
        "unexpected WallClockTest output: {wall_clock_stdout}"
    );
    let gradient_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.GradientCanvasTest"),
        "java GradientCanvasTest",
    );
    assert!(
        gradient_stdout.contains("GradientCanvasTest: all 8 suites passed"),
        "unexpected GradientCanvasTest output: {gradient_stdout}"
    );
    let shapes = stage.0.join("bound-shapes");
    bound_shapes::write(&shapes);
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.BoundShapesTest")
            .arg(&shapes),
        "java BoundShapesTest",
    );
    let video_controls_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.VideoControlsTest"),
        "java VideoControlsTest",
    );
    assert!(
        video_controls_stdout.contains("VideoControlsTest: all 13 suites passed"),
        "unexpected VideoControlsTest output: {video_controls_stdout}"
    );
    let http_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.HttpTransportTest"),
        "java HttpTransportTest",
    );
    assert!(
        http_stdout.contains("HttpTransportTest: all cases passed"),
        "unexpected HttpTransportTest output: {http_stdout}"
    );

    audio_host::check(&kotlinc, &jdk, &stage.0, &run_cp, &full_classes);
}

#[test]
#[ignore = "compiles the installed speech provider against a controllable Android voice"]
fn speech_ranges_belong_to_the_current_utterance() {
    provider::run("speech-synthesis", "Speech");
}

#[test]
#[ignore = "compiles the installed audio provider against a controllable static track"]
fn audio_mixes_before_replacement_and_retires_pending_starts() {
    provider::run("audio", "Audio");
}

#[test]
#[ignore = "compiles the installed MIDI provider against controllable Android devices"]
fn midi_notes_keep_their_time_across_split_and_running_messages() {
    provider::run("midi", "Midi");
}

#[test]
#[ignore = "compiles the installed microphone provider against a controllable recorder"]
fn microphone_samples_keep_their_time_across_drops_and_pauses() {
    provider::run("microphone", "Microphone");
}

#[test]
#[ignore = "compiles the sound player against a stand-in library, focus and thread"]
fn sounds_end_together_and_start_only_with_a_new_hit() {
    let hybrid = repo_root().join("android/hybrid");
    let mut sources = vec![
        hybrid.join("app/src/main/java/exact/android/sounds/Sounds.kt"),
        hybrid.join("tests/jvm/SoundSession.kt"),
    ];
    collect_files(&hybrid.join("tests/jvm/sounds"), "kt", None, &mut sources);
    provider::check("SoundsTest", "exact.android", &sources);
}

/// The writer's JNI object is in its file. The test has its own, so that no library is needed.
#[test]
#[ignore = "compiles the writer of `copyText` against a stand-in activity, clipboard and session"]
fn a_copy_that_is_too_large_is_refused_once_and_keeps_the_clipboard() {
    let root = repo_root();
    let hybrid = root.join("android/hybrid");
    let writer = hybrid.join("app/src/main/java/exact/android/clipboard/ExactClipboardWriter.kt");
    let source = fs::read_to_string(writer).unwrap();
    let class = source.find("internal class ExactClipboardWriter").unwrap();
    let object = source.find("internal object ClipboardNative").unwrap();
    let stage = TempDir(
        std::env::temp_dir().join(format!("exact-clipboard-writer-{}", std::process::id())),
    );
    fs::create_dir(&stage.0).unwrap();
    let staged = stage.0.join("ExactClipboardWriter.kt");
    fs::write(&staged, [&source[..object], &source[class..]].concat()).unwrap();
    let doubles = root.join("modules/packages/clipboard/tests/android-write");
    let sources = [
        staged,
        root.join("modules/packages/clipboard/android/ClipboardText.kt"),
        doubles.join("Content.kt"),
        doubles.join("Framework.kt"),
        hybrid.join("tests/jvm/url/Log.kt"),
        hybrid.join("tests/jvm/clipboard/ClipboardWriterTest.kt"),
    ];
    provider::check("ClipboardWriterTest", "exact.android", &sources);
}

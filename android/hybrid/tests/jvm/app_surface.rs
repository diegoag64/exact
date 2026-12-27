//! The host of an app's own surfaces, between a stand-in view, page and threads.
use super::*;

const HOST: &str = "app/src/main/java/exact/android/world/ExactSurfaceHost.kt";

/// A fault of the host that the test must refuse: its name, and a text to replace once.
const SEEDS: [(&str, &str, &str); 45] = [
    (
        "only_one",
        "mounted.count { !it.ending } < 4",
        "mounted.isEmpty()",
    ),
    (
        "failed_pane_counts",
        "mounted.count { !it.ending } < 4",
        "mounted.size < 4",
    ),
    (
        "outgoing_pane_counts",
        "if (shown.none(current.row::isSame)) unmount(current)",
        "if (shown.none(current.row::isSame)) activity.postOwnerResult { unmount(current) }",
    ),
    (
        "first_texture",
        "surfaces.find { it.matches(node) }",
        "surfaces.firstOrNull()",
    ),
    (
        "first_recipient",
        "ExactWorldSurface.POST_ACCEPTED -> continue",
        "ExactWorldSurface.POST_ACCEPTED -> return",
    ),
    ("no_scale", "canvas.scale(width / w, height / h)", "Unit"),
    (
        "failure_keeps_view",
        "                        unmount(next)\n",
        "",
    ),
    (
        "cached_parent",
        "page.scene.markAncestors(row.node, ancestors)",
        "Unit",
    ),
    ("old_parent", "ancestors.clear()", "Unit"),
    ("wrong_mount", " && node.generation == row.generation", ""),
    (
        "cached_frame",
        "        dirty()\n        super.",
        "        super.",
    ),
    ("no_size", "texture.layout(0, 0, w, h)", "Unit"),
    ("square", "if (corners != null) clipPath(corners)", "Unit"),
    (
        "no_clip",
        "if (!ready) canvas.clipRect(0f, 0f, 0f, 0f)",
        "Unit",
    ),
    ("no_invalidation", "        invalidate()\n", ""),
    ("no_draw", "        texture.draw(canvas)", "        Unit"),
    ("stalled", "current.texture.draw(canvas)", "Unit"),
    ("no_limit", "w > limit || h > limit", "false"),
    (
        "changed_args",
        "current != null -> current.surface.setArgs(row.args)",
        "current != null -> Unit",
    ),
    ("first_args", "        next.surface.setArgs(row.args)\n", ""),
    (
        "mounts_again",
        "if (shown.none(current.row::isSame))",
        "if (shown.none { it.isSame(current.row) && it.args.contentEquals(current.row.args) })",
    ),
    ("generation", " && generation == other.generation", ""),
    (
        "args_after_posts",
        "activity.postOwnerResult { show(shown) }",
        "activity.postOwnerResult { activity.postOwnerResult { show(shown) } }",
    ),
    ("lost_text", "held = text\n", "held = null\n"),
    (
        "failure_first",
        "held ?: take()",
        "held ?: if (failure != null && !failed) null else take()",
    ),
    (
        "failure_again",
        "            failed = failed || why != null\n",
        "",
    ),
    (
        "no_retry",
        "for (current in mounted) retry(current.report)",
        "Unit",
    ),
    (
        "no_retry_of_a_refusal",
        "for (report in ended) retry(report)",
        "Unit",
    ),
    (
        "endless_retry",
        "ended = ended.filter { shown.any(it.row::isSame) }",
        "Unit",
    ),
    ("no_drain", "        if (gave) activity.drainOwner()\n", ""),
    ("lives_on", "        last.surface.onDestroy()\n", ""),
    ("view_stays", "        root.removeView(last.view)\n", ""),
    (
        "fifth_is_silent",
        "                        hear(report)\n                    }\n                }\n            }",
        "                    }\n                }\n            }",
    ),
    (
        "refused_again",
        "ended.any { it.row.isSame(row) } -> continue",
        "false -> continue",
    ),
    ("any_name", "current.row.name != name || ", ""),
    ("silent_drop", "\"its earlier messages wait\"", "return"),
    ("after_the_end", "        if (destroyed) return\n", ""),
    (
        "no_start",
        "        if (started) next.surface.onStart()\n",
        "",
    ),
    (
        "no_stop",
        "for (current in mounted) current.surface.onStop()",
        "Unit",
    ),
    (
        "no_first_turn",
        "        activity.owner.execute { activity.sessionHandle.takeIf { it != 0L }?.let(::turned) }\n",
        "",
    ),
    (
        "early_turn",
        "        if (!::activity.isInitialized) return\n",
        "",
    ),
    (
        "never_ready",
        "if (next in mounted) next.view.ready = true",
        "Unit",
    ),
    (
        "old_picture",
        "if (next in mounted) next.view.ready = true",
        "page.surfaces.firstOrNull()?.ready = true",
    ),
    (
        "revive_after_failure",
        "                        ended = ended + report\n",
        "",
    ),
    (
        "picture_after_unmount",
        "page.changeSurface(last.view, false)",
        "Unit",
    ),
];

/// Each seeded copy has a package of its own, so one compile holds them all.
#[test]
#[ignore = "compiles the host of an app's own surfaces with kotlinc and runs SurfaceHostTest on the JVM"]
fn an_app_surface_and_its_page_hear_each_other_in_order() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let sdk = tools::android_jar(36, true);
    let hybrid = repo_root().join("android/hybrid");
    let stage = TempDir(std::env::temp_dir().join(format!("exact-surface-{}", std::process::id())));
    fs::create_dir(&stage.0).unwrap();
    let doubles = hybrid.join("tests/jvm/surface");
    let mut compile = kotlinc();
    compile
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(std::env::join_paths([&sdk, &stdlib]).unwrap())
        .args(
            [
                "Android", "Context", "Graphics", "Layout", "Log", "Surface", "View",
            ]
            .map(|n| doubles.join(format!("{n}.kt"))),
        );
    let sources = [
        hybrid.join(HOST),
        hybrid.join("app/src/main/java/exact/android/texture/TextureHolder.kt"),
        doubles.join("Host.kt"),
        doubles.join("SurfaceHostTest.kt"),
    ]
    .map(|path| {
        let source = fs::read_to_string(&path).unwrap();
        compile.arg(&path);
        (path, source)
    });
    for (name, from, to) in SEEDS {
        assert_eq!(
            sources[..2]
                .iter()
                .map(|(_, s)| s.matches(from).count())
                .sum::<usize>(),
            1,
            "{name}"
        );
        // Kotlin names the class of `main` after its file.
        let copies = stage.0.join(name);
        fs::create_dir(&copies).unwrap();
        for (index, (path, source)) in sources.iter().enumerate() {
            let package = format!("package exact.android.{name}\n");
            let mut seeded = source.replacen("package exact.android\n", &package, 1);
            if index < 2 {
                seeded = seeded.replacen(from, to, 1);
            }
            let staged = copies.join(path.file_name().unwrap());
            fs::write(&staged, seeded).unwrap();
            compile.arg(staged);
        }
    }
    let jar = stage.0.join("surface.jar");
    run_checked(compile.arg("-d").arg(&jar), "kotlinc SurfaceHostTest");
    let run = |package: &str| {
        let mut java = jdk.command("java");
        java.arg("-cp")
            .arg(std::env::join_paths([&jar, &stdlib, &sdk]).unwrap())
            .arg(format!("{package}.SurfaceHostTestKt"));
        java
    };
    let output = run_checked(&mut run("exact.android"), "java SurfaceHostTest");
    assert!(output.contains("SurfaceHostTest passed"), "{output}");
    for (name, ..) in SEEDS {
        let output = run(&format!("exact.android.{name}")).output().unwrap();
        let why = tools::diagnostic(&output.stderr);
        // The stack of a refusal goes through the test's `main`.
        let refused = !output.status.success() && why.contains("SurfaceHostTestKt.main");
        assert!(refused, "{name} was not refused\n{why}");
    }
}

#[test]
#[ignore = "compiles the surface rasterizer with kotlinc and runs it on the JVM"]
fn surface_glyphs_use_the_page_fonts_and_encode_the_bitmap() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let hybrid = repo_root().join("android/hybrid");
    let stage = TempDir(std::env::temp_dir().join(format!("exact-glyphs-{}", std::process::id())));
    fs::create_dir(&stage.0).unwrap();
    let jar = stage.0.join("glyphs.jar");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stdlib)
            .arg(hybrid.join("app/src/main/java/exact/android/world/SurfaceNative.kt"))
            .args(
                ["Android", "Graphics", "Log", "Surface", "GlyphTest"]
                    .map(|n| hybrid.join(format!("tests/jvm/surface/{n}.kt"))),
            )
            .arg("-d")
            .arg(&jar),
        "kotlinc GlyphTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&jar, &stdlib]).unwrap())
            .arg("exact.android.GlyphTestKt"),
        "java GlyphTest",
    );
}

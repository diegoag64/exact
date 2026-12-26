use super::*;

#[test]
fn a_recognizer_edit_gets_a_new_wasm_target() -> std::io::Result<()> {
    use std::{ffi::OsStr, fs};

    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for package in ["web/motion", "motion", "color", "num"] {
        fs::create_dir_all(root.join(package).join("src"))?;
        fs::write(root.join(package).join("Cargo.toml"), "")?;
    }
    for file in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"] {
        fs::write(root.join(file), "")?;
    }
    fs::create_dir(root.join("motion/src/gesture"))?;
    let file = root.join("motion/src/gesture/runtime.rs");
    fs::write(&file, "old")?;
    let (first, _) = motion_build(root, root)?;
    fs::write(&file, "new")?;
    let (second, cargo) = motion_build(root, root)?;
    assert_ne!(second, first);
    let env: BTreeMap<_, _> = cargo.get_envs().collect();
    for key in ["CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"] {
        assert_eq!(env[OsStr::new(key)], Some(second.as_os_str()), "{key}");
    }
    fs::write(file, "old")?;
    assert_eq!(motion_build(root, root)?.0, first);
    fs::write(root.join("rust-toolchain.toml"), "new pin")?;
    assert_ne!(motion_build(root, root)?.0, first);
    Ok(())
}

#[test]
fn a_page_measures_its_elements_or_keeps_the_rules_of_a_swipe_only_when_it_says_so() {
    for (gesture, measures, cancels, cues) in [
        ("swipe(both, knee=25%, commit=200)", true, false, false),
        ("swipe(both, knee=64, commit=200)", false, false, false),
        ("swipe(both, cancel-press=knee)", false, true, false),
        ("swipe(both, haptic=none)", false, false, true),
        ("pan(x)", false, false, false),
    ] {
        let source =
            format!("component App:\n  view:\n    box gesture=\"{gesture}\" width=\"50%\"\n");
        let plan = contract::compile(&source).unwrap();
        let motion = Motion::admit(&Plan::new(&plan), &mut Default::default());
        assert!(motion.surface);
        assert_eq!(motion.percent_knee, measures, "{gesture}");
        assert_eq!(motion.cancel_press, cancels, "{gesture}");
        assert_eq!(motion.swipe_haptic, cues, "{gesture}");
    }
}

#[test]
fn apple_gestures_builds_on_static_web_with_motion_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("apple-gestures");
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/apple-gestures");
    let html = crate::tests::publish(&app, &output);
    let engine = crate::tests::addressed(&output, "motion.*.wasm").unwrap();
    let module = crate::tests::addressed(&output, "exact-motion.*.mjs").unwrap();
    let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_owned();
    assert!(
        html.contains(&format!("import('/{}')", name(&module))),
        "{html}"
    );
    let source = std::fs::read_to_string(&module).unwrap();
    assert!(source.contains(&format!("URL('{}'", name(&engine))));
    for gesture in [
        "swipe(both, knee=64, commit=110, resistance=0.2)",
        "detents(translate, -220, -110, 0, resistance=0.2, scroll=handoff)",
    ] {
        assert!(html.contains(gesture), "{html}");
    }
    assert!(
        html.contains("data-reorderfor") || html.contains("single-list"),
        "{html}"
    );
}

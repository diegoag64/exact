use super::*;

#[test]
fn migration_locates_only_child_tasks_that_need_a_root_timer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = r#"use Clock as Face from "./clock.contract"
component Dashboard
  task refresh mount
    every(1000, update)
  action update
    let done = true
  view
    column
      Face()
      for row in [1, 2] key=row
        Face()
        Face()
      if true
        Badge()
component Badge
  task expire mount
    after(500, dismiss)
  action dismiss
    let done = true
  view
    text "task refresh mount"
"#;
    // The shape gains a closing brace before the first component in this import.
    let clock = r#"shape Time
  hour: number
component Clock
  state running = true
  task pulse when running and true
    every(1000, tick)
  task stop mount
    after(5000, tick)
  action tick
    running = false
  view
    text "Clock"
"#;
    std::fs::write(root.join("app.contract"), app).unwrap();
    std::fs::write(root.join("clock.contract"), clock).unwrap();
    std::fs::write(root.join("unrelated.contract"), app).unwrap();
    let mut steps = Vec::new();
    migration::migration_checklist(root, &mut steps).unwrap();
    let warnings: Vec<_> = steps
        .iter()
        .filter(|s| s.contains("syntax-child-request-place"))
        .collect();
    assert_eq!(warnings.len(), 2, "{steps:?}");
    for (site, child, task) in [
        ("clock.contract:5:3", "Clock", "pulse"),
        ("clock.contract:7:3", "Clock", "stop"),
    ] {
        assert!(
            warnings.iter().any(|s| s.starts_with(site)
                && s.contains(child)
                && s.contains("Dashboard")
                && s.contains(&format!("task {task} when visible"))
                && s.contains("per instance")),
            "{steps:?}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(root.join("clock.contract")).unwrap(),
        clock
    );
}

#[test]
fn web_bundle_skips_size_measurement() {
    let temp = tempfile::tempdir().unwrap();
    for development in [false, true] {
        let options = exact_static_web::Build {
            app: Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello"),
            out: temp.path().join(development.to_string()),
            development,
            fragment: None,
        };
        let site = publish_web(&options, "test");
        let files = site.result["files"].as_array().unwrap();
        assert!(!files.is_empty());
        assert!(files.iter().all(|f| f.get("brotli").is_none()));
    }
}

#[test]
fn macos_sdk_accepts_a_versioned_xcode_bundle_or_its_developer_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let bundle = tmp.path().join("Xcode-Beta.app");
    let developer = bundle.join("Contents/Developer");
    let sdks = developer.join("Platforms/MacOSX.platform/Developer/SDKs");
    std::fs::create_dir_all(&sdks).unwrap();
    assert!(!has_macos_sdk(&bundle));
    std::fs::create_dir(sdks.join("MacOSX.sdk")).unwrap();
    assert!(has_macos_sdk(&bundle) && has_macos_sdk(&developer));
}

pub(super) fn development_driver(cwd: &Path) -> impl Fn() -> std::process::Command + 'static {
    let chain = cwd.join("test.keychain-db");
    move || {
        let mut command = std::process::Command::new("/usr/bin/python3");
        command
            .args(["-IBS", "tests/build_ios/development.py", "sign"])
            .arg(&chain);
        command
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_development_publication() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    // Python owns the temporary keychain for the lifetime of the CLI requests.
    let mut fixture = Command::new("/usr/bin/python3")
        .args(["-IB", "tests/build_ios/development.py", "publish"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = fixture.stdin.as_mut().unwrap();
    let manifest = HostPackManifest::default_for(SdkTarget::Device);
    writeln!(input, "{}", json!(manifest)).unwrap();
    let mut published = false;
    for request in BufReader::new(fixture.stdout.take().unwrap()).lines() {
        let (cwd, args): (PathBuf, Vec<String>) = serde_json::from_str(&request.unwrap()).unwrap();
        let result = crate::run(&args, &cwd);
        published |= result.result["signed"] == true;
        writeln!(input, "{}", json!(result)).unwrap();
    }
    assert!(fixture.wait().unwrap().success() && published);
}

#[cfg(windows)]
#[test]
fn android_relink_refuses_video_and_generated_activity() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let check = |manifest: &str, node: &str, reason: &str| {
        std::fs::write(app.join("app.json"), manifest).unwrap();
        std::fs::write(
            app.join("app.contract"),
            format!("component App:\n  view:\n    {node}\n"),
        )
        .unwrap();
        let err = android::compile(app, true).err().unwrap();
        assert!(err.contains(reason), "{err}");
    };
    let hello = include_str!("../../../../apps/hello/app.json");
    check(
        hello,
        r#"video src="https://example.com/clip.mp4""#,
        "text or images",
    );
    check(
        &hello.replacen('{', r#"{"orientation":"portrait","#, 1),
        r#"text "Hi""#,
        "generated host providers",
    );
}

#[cfg(windows)]
#[test]
fn android_images_keep_nested_paths_and_skip_private_files() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("assets");
    let dest = tmp.path().join("out");
    for name in [
        "icons/test.PNG",
        "icons/private.txt",
        ".cache/debug.png",
        ".hidden.jpg",
        "hidden.png",
        "private/photo.jpg",
    ] {
        let path = src.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"current").unwrap();
    }
    for name in ["hidden.png", "private"] {
        assert!(std::process::Command::new("attrib.exe")
            .arg("+H")
            .arg(src.join(name))
            .status()
            .unwrap()
            .success());
    }
    let outside = tmp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("private.png"), b"secret").unwrap();
    assert!(std::process::Command::new("cmd.exe")
        .current_dir(tmp.path())
        .args(["/d", "/c", "mklink", "/J", r"assets\linked", "outside"])
        .status()
        .unwrap()
        .success());
    if let Err(e) =
        std::os::windows::fs::symlink_file(outside.join("private.png"), src.join("link.png"))
    {
        assert_eq!(e.raw_os_error(), Some(1314), "{e}");
    }
    assert!(src.join("linked/private.png").is_file());
    android::copy_images(&src, &dest).unwrap();
    android::copy_images(&src.join("private"), &dest).unwrap();
    android::copy_images(&src.join("linked"), &dest).unwrap();
    assert_eq!(
        std::fs::read(dest.join("icons/test.PNG")).unwrap(),
        b"current"
    );
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 1);
    assert_eq!(std::fs::read_dir(dest.join("icons")).unwrap().count(), 1);
}

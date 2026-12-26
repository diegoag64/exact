use super::{check_native_fixture, fs, repo_root, Path, Simulator};
use exact_apple_tool::{build::native_views::local, run, run_swift, strings, Result};

#[test]
#[ignore = "answers the camera prompt on an owned iOS simulator"]
fn scanner_asks_when_active_and_reports_a_refusal() -> Result<()> {
    check_native_fixture(
        "barcode-scanner",
        "../../../modules/packages/barcode-scanner/tests/ticket/app.contract",
        "testScannerPermission",
        include_str!("../../../../modules/packages/barcode-scanner/tests/ticket/Observe.swift"),
    )
}

#[test]
fn barcode_scanner_links_its_provider_and_purpose_only_when_placed() {
    let dir = repo_root().join("modules/packages/barcode-scanner/tests/ticket");
    let mut placed = contract::compile_path(&dir.join("app.contract")).unwrap();
    let packages = local::ios(&placed, &dir).unwrap();
    assert!(packages.views && packages.selected() && !packages.calls);
    assert_eq!(
        packages.purposes.into_iter().collect::<Vec<_>>(),
        [(
            "NSCameraUsageDescription".into(),
            "Scan the code on a ticket.".into()
        )]
    );
    let hello = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    assert!(!local::ios(&hello, &dir).unwrap().selected());
    assert!(local::macos(&placed, &dir).is_err());
    placed.views[0].extension = placed.views[0].tag;
    assert!(local::ios(&placed, &dir)
        .err()
        .unwrap()
        .contains("Recompile"));
}

/// Each edit removes one rule of the provider; the probe refuses it with the message.
const SEEDS: &[(&str, &str, &str, &str)] = &[
    (
        "BarcodeScanner.swift",
        "active && picture.window != nil",
        "active",
        "the camera ran outside a window",
    ),
    (
        "BarcodeScanner.swift",
        "return camera.stop()",
        "return",
        "the camera ran while the view was not active",
    ),
    (
        "BarcodeScanner.swift",
        "picture.bounds.contains(",
        "picture.bounds.insetBy(dx: -999, dy: 0).contains(",
        "a code outside the view was reported",
    ),
    (
        "BarcodeScanner.swift",
        "guard allowed else",
        "guard allowed || true else",
        "a refused permission was silent",
    ),
    (
        "Sightings.swift",
        ".dropFirst().reversed()",
        ".dropFirst()",
        "the corners do not run clockwise from the top left",
    ),
    (
        "Sightings.swift",
        "$0.value <= Self.absence",
        "$0.value <= Self.absence / 4",
        "a code that stayed in the picture was reported again",
    ),
    (
        "Sightings.swift",
        "$0.value <= Self.absence",
        "$0.value <= Self.absence * 100",
        "a code that came back was not reported",
    ),
    (
        "Sightings.swift",
        "formats.contains(.upcA)",
        "formats.isEmpty",
        "UPC-A did not arrive alone with its 12 digits",
    ),
];

/// The Simulator has no camera, so a double of `ScannerCamera` reads pictures from a file.
#[test]
#[ignore = "runs the scanner view on an owned iOS simulator"]
fn scanner_reports_the_codes_of_a_picture_once() -> Result<()> {
    let package = repo_root().join("modules/packages/barcode-scanner");
    let app = package.join("tests/ticket");
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let temp = tempfile::tempdir()?;
    let out = temp.path();
    let sdk = run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    local::ios(&plan, &app)?.attach(
        &local::Build {
            out,
            cache: out,
            resources: out,
            sdk: &sdk,
            sdk_name: "iphonesimulator",
            triple: "arm64-apple-ios17.0-simulator",
            has_exact_modules: false,
        },
        &mut vec![],
    )?;
    let compile = |name: &str, seed: Option<(&str, &str, &str)>| -> Result<std::path::PathBuf> {
        let dir = out.join(name);
        fs::create_dir(&dir)?;
        let mut sources = vec![
            out.join("ExactBarcodeScannerBindings.swift"),
            package.join("tests/FileCamera.swift"),
            package.join("tests/Scanning.swift"),
        ];
        for file in ["BarcodeScanner.swift", "Sightings.swift"] {
            let mut text = fs::read_to_string(package.join("swift").join(file))?;
            if let Some((_, from, to)) = seed.filter(|s| s.0 == file) {
                assert_eq!(text.matches(from).count(), 1, "{from}");
                text = text.replace(from, to);
            }
            sources.push(dir.join(file));
            fs::write(dir.join(file), text)?;
        }
        let probe = dir.join("probe");
        let mut args = strings(&["--sdk", "iphonesimulator", "swiftc", "-parse-as-library"]);
        args.extend(strings(&["-swift-version", "6", "-target"]));
        args.extend(strings(&[
            "arm64-apple-ios17.0-simulator",
            "-lExactAppModules",
        ]));
        args.push("-lExactModules".into());
        let text = |path: &Path| path.display().to_string();
        args.extend(["-I".into(), text(out), "-L".into(), text(out)]);
        args.extend(sources.iter().map(|path| text(path)));
        args.extend(["-o".into(), text(&probe)]);
        run_swift(&args, out)?;
        Ok(probe)
    };
    let mut device = Simulator::named(&format!("barcode-scanner-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        let answer = |probe: &Path| -> Result<String> {
            let output = device.run_probe(probe)?;
            Ok([output.stdout, output.stderr]
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .concat())
        };
        let report = answer(&compile("pass", None)?)?;
        assert!(report.starts_with("passed"), "{report}");
        for (index, &(file, from, to, message)) in SEEDS.iter().enumerate() {
            let report = answer(&compile(&index.to_string(), Some((file, from, to)))?)?;
            assert!(
                report.starts_with(&format!("FAIL {message}")),
                "{message}: {report}"
            );
        }
        Ok(())
    })();
    device.delete()?;
    result
}

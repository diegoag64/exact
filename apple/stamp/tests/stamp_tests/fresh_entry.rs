use super::*;

#[test]
fn a_template_runs_an_app_that_sets_its_first_page_audio_session_and_permissions() {
    let app = TempDir::new().unwrap();
    let sdk = SdkTarget::Device;
    let manifest = HostPackManifest::default_for(sdk);
    write_hello_app(
        app.path(),
        serde_json::json!({
            "app":{"id":"com.example.entry","name":"Entry"},
            "start_url":"/gallery", "audio_session":"playback",
            "permissions":{"android.permission.CAMERA":"Scan a page."}
        }),
    );
    fs::write(
        app.path().join("app.contract"),
        r#"routes nav:
  home "/"
  gallery "/gallery"
component App:
  view:
    text "Entry"
"#,
    )
    .unwrap();
    let result = classify_template(app.path(), sdk, &manifest);
    assert!(result.stampable, "{:?}", result.native_reasons);
}

#[test]
fn the_plist_carries_a_first_page_other_than_the_root() {
    let plist = |start: &str| {
        let app = contract::Manifest {
            json: serde_json::json!({"start_url":start}),
            ..contract::Manifest::default()
        };
        PlistOptions::minimal("com.example.entry", "Entry")
            .with_manifest(&app)
            .map(|options| render_info_plist(&options))
    };
    assert!(plist("/gallery?a=1&b=2")
        .unwrap()
        .contains("<key>ExactStartLocation</key><string>/gallery?a=1&amp;b=2</string>"));
    for root in ["", "/"] {
        assert!(!plist(root).unwrap().contains("ExactStartLocation"));
    }
    assert!(plist("/gallery\u{1}").is_err());
}

/// Every prebuilt host opens the location it reads, and an app without routes has only the root.
#[test]
fn a_stamped_app_starts_at_its_start_url_if_it_has_routes() {
    let sdk = SdkTarget::Simulator;
    let pack = TempDir::new().unwrap();
    build_host_pack(pack.path(), sdk, COMMIT_A, "core");
    for routes in ["", "routes nav:\n  home \"/\"\n  gallery \"/gallery\"\n"] {
        let app = TempDir::new().unwrap();
        write_hello_app(
            app.path(),
            serde_json::json!({
                "app":{"id":"com.example.entry","name":"Entry"}, "start_url":"/gallery"
            }),
        );
        let source = format!("{routes}component App:\n  view:\n    text \"Entry\"\n");
        fs::write(app.path().join("app.contract"), source).unwrap();
        let out = TempDir::new().unwrap();
        let request = StampRequest {
            app_dir: app.path(),
            host_pack_dir: pack.path(),
            out_dir: out.path(),
            sdk,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_A),
            allow_unpinned_host_pack: false,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        };
        let bundle = stamp(&request, |_| {}).unwrap().bundle_path;
        let plist = fs::read_to_string(bundle.join("Info.plist")).unwrap();
        let starts = plist.contains("<key>ExactStartLocation</key><string>/gallery</string>");
        assert_eq!(starts, !routes.is_empty(), "{plist}");
    }
}

#[test]
fn native_tabs_accept_bundled_png_icons() {
    let source = r#"routes nav
  tab home "/"
  tab saved "/saved"
component App
  action pick(name: string)
    nav = select(nav, name)
  view
    row role="tablist"
      button role="tab" press=pick("home")
        image "symbol:house" alt=""
        text "Home"
      button role="tab" press=pick("saved")
        image "symbol:star" alt=""
        text "Saved"
"#;
    for (icon, native) in [
        ("symbol:house", true),
        ("assets/icons/home.png", true),
        ("assets/icons/home.jpg", false),
        ("assets/../home.png", false),
        ("https://example.org/home.png", false),
    ] {
        let plan = contract::compile(&source.replace("symbol:house", icon)).unwrap();
        assert_eq!(
            exact_core_link::plan_uses_native_tab_bar(&plan),
            native,
            "{icon}"
        );
    }
}

#[test]
fn sidebar_tabs_follow_the_placement() {
    let app = |placement: &str| {
        let source = format!(
            r#"component App:
  state wide = false
  action widen:
    wide = true
  view:
    row role="tablist" {placement}:
      button "Widen" press=widen
"#
        );
        exact_core_link::plan_uses_sidebar_tabs(&contract::compile(&source).unwrap())
    };
    assert!(app(r#"toolbarPlacement="sidebar-adaptable""#));
    assert!(app(r#"toolbarPlacement=(wide ? "sidebar-adaptable" : "")"#));
    assert!(!app(r#"toolbarPlacement="bottom""#));
    assert!(!app(""));
}

#[test]
fn only_apple_hosts_take_face_options() {
    let marker = exact_plan::code_links::FACE_OPTIONS;
    for (name, attribute) in [
        ("font_variant_caps", r#"font-variant-caps="small-caps""#),
        ("symbol_variant", r#"-exact-symbol-variant="fill""#),
        ("allows_tightening", "-exact-allows-tightening=true"),
    ] {
        let page = |attribute: &str| {
            let source = format!(
                "component App:\n  view:\n    column:\n      text \"Read Later\" {attribute}\n"
            );
            contract::compile(&source).unwrap()
        };
        let plan = page(attribute);
        for (plan, linked) in [(&plan, true), (&page(""), false)] {
            for product in [
                exact_core_link::emit_uikit(plan, false, false, true, false),
                exact_core_link::emit_appkit(plan, false, false, true, false),
            ] {
                assert_eq!(product.unwrap().contains(marker), linked, "{name}");
            }
        }
        for refusal in [
            exact_core_link::emit_android(&plan)
                .unwrap_err()
                .to_string(),
            exact_core_link::emit(&plan).unwrap_err().to_string(),
        ] {
            assert!(refusal.contains(&format!("style.{name}")), "{refusal}");
        }
    }
}

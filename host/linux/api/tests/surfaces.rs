//! Which apps may draw a canvas with their own Rust types, and what others keep (LLP 1009).
use exact_linux_api::{describe, surfaces, App};
use std::{fs, path::Path};

const METER: &str = r#","surfaces":{"meter":"meter::Meter"}"#;

fn check(root: &Path, more: &str, view: &str) -> Result<App, String> {
    let manifest = format!(r#"{{"app":{{"id":"org.example.meter","name":"Meter"}}{more}}}"#);
    fs::write(root.join("app.json"), manifest).unwrap();
    let source = format!("component App:\n  view:\n    column:\n      {view}\n");
    describe(root, &contract::compile(&source).unwrap(), false)
}

#[cfg(not(feature = "surfaces"))]
#[test]
fn seeded_a_presenter_without_surfaces_names_the_feature() {
    let root = tempfile::tempdir().unwrap();
    let refused = check(
        root.path(),
        METER,
        "canvas surface=meter width=100 height=40",
    );
    assert_eq!(refused.unwrap_err(), surfaces::REPAIR);
}

#[cfg(feature = "surfaces")]
#[test]
fn seeded_a_canvas_needs_a_row_of_its_name() {
    let root = tempfile::tempdir().unwrap();
    let canvas = "canvas surface=meter width=100 height=40 message=heard";
    let view = |surface: &str| {
        canvas
            .replace("meter", surface)
            .replace(" message=heard", "")
    };
    let app = check(root.path(), METER, &view("meter")).unwrap();
    assert!(app.surfaces.unwrap().names.contains("meter"));
    let refused = check(root.path(), METER, &view("log")).unwrap_err();
    let wanted =
        "surface \"log\" has no drawer. Name its Rust type under \"surfaces\" in app.json.";
    assert_eq!(refused, wanted);
    // No row at all leaves the refusal that a canvas had.
    let refused = check(root.path(), "", &view("meter")).unwrap_err();
    assert!(refused.contains("embedded surfaces"), "{refused}");
    let fails = canvas.replace("message=heard", "error=heard");
    let source = |view: &str| {
        format!("component App:\n  state why = \"\"\n  action heard(text: string):\n    why = text\n  view:\n    {view}\n")
    };
    let plan = contract::compile(&source(&fails)).unwrap();
    let refused = describe(root.path(), &plan, false).unwrap_err();
    assert_eq!(
        refused,
        "surface \"meter\" raises no error. Remove error= from its canvas."
    );
}

#[cfg(feature = "surfaces")]
#[test]
fn seeded_a_canvas_takes_the_scrolls_that_a_surface_can_leave() {
    let root = tempfile::tempdir().unwrap();
    let canvas = "canvas surface=meter width=100 height=40 touch-action=";
    for action in ["auto", "none", "pan-x", "pan-y"] {
        check(root.path(), METER, &format!("{canvas}{action:?}")).unwrap();
    }
    for action in [
        r#""pinch-zoom""#,
        r#""manipulation""#,
        r#"(1 > 2 ? "pan-x" : "pan-y")"#,
    ] {
        let refused = check(root.path(), METER, &format!("{canvas}{action}")).unwrap_err();
        assert!(refused.contains("touch-action"), "{refused}");
    }
}

#[test]
fn seeded_an_app_without_surfaces_keeps_its_bytes() {
    let root = tempfile::tempdir().unwrap();
    let app = check(root.path(), "", r#"text "Hello""#).unwrap();
    assert!(!serde_json::to_string(&app).unwrap().contains("surfaces"));
}

/// `app.json` serves every host, and the Linux entry can leave the canvas out.
#[test]
fn seeded_an_entry_without_a_canvas_has_no_surfaces() {
    let root = tempfile::tempdir().unwrap();
    let app = check(root.path(), METER, r#"text "Hello""#).unwrap();
    assert!(app.surfaces.is_none());
}

#[test]
fn seeded_the_library_of_another_build_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join(surfaces::FILE);
    fs::write(&file, "one build").unwrap();
    let mut surfaces = surfaces::Surfaces {
        names: Default::default(),
        sha256: String::new(),
    };
    surfaces.seal(&file).unwrap();
    surfaces.check(&file).unwrap();
    fs::write(&file, "another build").unwrap();
    let refused = surfaces.check(&file).unwrap_err();
    assert!(
        refused.ends_with("surface.so is of another build of this app"),
        "{refused}"
    );
}

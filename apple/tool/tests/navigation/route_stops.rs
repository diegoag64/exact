//! A page that chooses among the stops of its open sheet, in a fixed build.
use super::super::{build, fixture, json, walk_with_capture, Options, Result, Simulator, Value};

const SOURCE: &str = r#"routes nav:
  reader "/":
    lookup "/lookup" modal detents="120 medium large" undimmed="120"
component App:
  state editing = false
  state draft = ""
  state stop = "120"
  state asked = 0
  action lookupWord:
    nav = push(nav, "/lookup")
  action close:
    nav = back(nav)
  action edit:
    editing = !editing
  action type(value: string):
    draft = value
  action rest(at: string):
    stop = at
    asked = asked + 1
  view:
    main navigationKey=`${top(nav).id}` navigationBack="close" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "reader":
          column navigationKey=`${e.id}` navigationBar="none" position="absolute" inset=0 padding-top=80:
            button "Look up" press=lookupWord height=44
        else:
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationBar="none" navigationScroll="entry" position="absolute" inset=0 padding-top=16 navigationDetent=(editing ? "medium large" : "120 medium large") navigationSelectedDetent=stop navigationDetentRequest=asked:
            row height=44:
              button "Edit note" press=edit
              button "Peek" press=rest("120")
              button "Tall" press=rest("large")
              button "Close" press=close
            input aria-label="Edit" value=draft input=type height=44
            scroll id="entry" flex=1 min-height=0:
              column height=2000:
                text "Definition"
"#;

#[test]
#[ignore = "drives a UIKit sheet whose page takes one of its stops away and gives it back"]
fn a_page_limits_the_stops_of_its_open_sheet() -> Result<()> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "route-stops",
        &fixture("route-stops", SOURCE),
    )?;
    let press = |name: &str| json!({"press": name, "wait-for-clock": "settle"});
    let steps = [
        press("Look up"),
        press("Edit note"),
        press("Peek"),
        press("Edit note"),
        press("Peek"),
        press("Tall"),
        json!({"edit": "Duo"}),
        json!({"sheet-offset": "48"}),
        press("Edit note"),
        press("Edit note"),
        press("Edit note"),
        press("Peek"),
        press("Close"),
        press("Look up"),
    ];
    let mut device = Simulator::named(&format!("route-stops-{}", std::process::id()))?;
    let walked = walk_with_capture(
        &mut device,
        &product,
        "/",
        &steps,
        "",
        &[],
        |_, _, _, _, _| Ok(None),
    );
    device.delete()?;
    let walked = walked?;
    let states = walked["walk"].as_array().unwrap();
    const PEEK: &str = "exact.route.2.pt.0";
    let (medium, large) = ("com.apple.UIKit.medium", "com.apple.UIKit.large");
    // The selected stop, the number of stops, and whether the page behind takes touches.
    for (at, stop, count, live) in [
        (1, PEEK, 3, true),
        (2, medium, 2, false),
        // The stop is not offered, so the request for it changes nothing, now or later.
        (3, medium, 2, false),
        (4, medium, 3, false),
        (5, PEEK, 3, true),
        (6, large, 3, false),
        (9, large, 2, false),
        (10, large, 3, false),
        (12, large, 2, false),
        // It opens without its first stop, at the next taller one.
        (14, medium, 2, false),
    ] {
        let state = &states[at];
        assert_eq!(state["stop"], stop, "step {at}: {state}");
        assert_eq!(state["stopCount"], count, "step {at}");
        assert_eq!(state["hits"]["Look up"] == "Look up", live, "step {at}");
        let undimmed = if count == 3 { json!(PEEK) } else { Value::Null };
        assert_eq!(state["undimmed"], undimmed, "step {at}");
    }
    let height = |at: usize| states[at]["sheetBounds"][3].as_f64().unwrap();
    assert!(height(2) > height(1) + 100. && height(6) > height(2) + 100.);
    assert_eq!(
        [height(4), height(9), height(10), height(14)],
        [height(2), height(6), height(6), height(2)]
    );
    for at in [9, 10] {
        for key in ["sheetPresentation", "sheetVisit", "sheetScrollY"] {
            assert!(!states[8][key].is_null(), "{key}");
            assert_eq!(states[at][key], states[8][key], "step {at}: {key}");
        }
        assert_eq!(states[at]["edit"]["text"], "Duo");
    }
    assert_eq!(states[8]["sheetScrollY"], 48.);
    // A second presentation differs in each of these readings.
    for key in ["sheetPresentation", "sheetScrollY"] {
        assert_ne!(states[14][key], states[12][key], "{key}");
    }
    Ok(())
}

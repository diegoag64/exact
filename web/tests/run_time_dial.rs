//! A design's dial that an action changes (LLP 1172.020 E3), as published for the web.
use exact_color::dial::{Formula, Hue};
use std::fmt::Write;
use std::path::{Path, PathBuf};

const DESIGN: &str = "forma appearance

dials
  hue: number = 295  in 0..360  step=1  runtime

theme
  bg.page = light-dark(oklch(0.985 0.005 hue), oklch(0.17 0.015 hue))
  text.primary = light-dark(oklch(0.25 0.03 hue), oklch(0.93 0.015 hue))  pair=bg.page
  primary.fill = light-dark(oklch(0.54 calc(0.11 + 0.1 * pow(max(0, cos((hue - 295) * 1deg)), 3)) hue), oklch(0.8 0.15 hue))
  primary.on-fill = light-dark(#ffffff, oklch(0.2 0.03 hue))  pair=primary.fill
  plain = light-dark(#336699, #99ccff)
";

const APP: &str = r##"component App:
  action pick(value: number):
    setDial("hue", value)
  view:
    column background-color="bg.page" color="text.primary" padding=16 gap=12:
      input type="range" min=0 max=360 step=1 value=dial("hue") input=pick aria-label="Hue" testId="hue"
      row background-color="primary.fill" color="primary.on-fill" padding=12 testId="row":
        text `Hue ${dial("hue")}` testId="text"
      row background-color="plain" testId="plain":
        text "Plain"
      row background-color="oklch(0.985 0.005 295)" testId="literal":
        text "Literal"
"##;

fn app(root: &Path, design: &str, contract: &str) -> PathBuf {
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(root.join("app.forma"), design).unwrap();
    std::fs::write(root.join("app.contract"), contract).unwrap();
    std::fs::write(root.join("app.json"), r##"{"name":"Dial","short_name":"Dial","id":"dev.exact.dial","start_url":"/","display":"standalone","theme_color":"#ffffff","background_color":"#ffffff","app":{"id":"dev.exact.dial","name":"Dial"}}"##).unwrap();
    root.into()
}

fn publish(app: &Path, out: &Path, development: bool, fragment: Option<&str>) -> String {
    let result = exact_static_web::build(&exact_static_web::Build {
        app: app.into(),
        out: out.into(),
        development,
        fragment: fragment.map(Into::into),
    });
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    std::fs::read_to_string(out.join("index.html")).unwrap()
}

/// Two run-time dials, a mode beside them, and subtrees that pin a mode or a scheme.
const MODES: &str = "forma appearance

axes
  tone = calm | vivid

dials
  hue: number = 295  in 0..360  step=1  runtime
  warm: number = 40  in 0..90  step=0.5  runtime

theme
  bg.page = light-dark(oklch(0.985 0.005 hue), oklch(0.17 0.015 hue))
  primary.fill = light-dark(oklch(0.54 0.1 hue), oklch(0.8 0.1 hue))
    when tone=vivid: light-dark(oklch(0.6 0.2 hue), oklch(0.7 0.2 calc(hue + 60)))
  ink = light-dark(oklch(0.3 0.1 warm), oklch(0.9 0.1 warm / 0.8))
    when tone=vivid: light-dark(#112233, oklch(0.8 0.1 warm))
  ring = light-dark(oklch(0.5 0.1 hue), #ffffff)
";

const MODES_APP: &str = r##"component App:
  action pick(value: number):
    setDial("hue", value)
  action warm(value: number):
    setDial("warm", value)
  action vivid:
    setMode("tone", "vivid")
  view:
    column background-color="bg.page" color="ink":
      input type="range" min=0 max=360 step=1 value=dial("hue") input=pick aria-label="Hue" testId="hue"
      input type="range" min=0 max=90 step=0.5 value=dial("warm") input=warm aria-label="Warm" testId="warm"
      button "Vivid" press=vivid testId="vivid"
      row background-color="primary.fill" testId="row":
        text "Follows the window" testId="text"
      column color-scheme="dark" testId="dark":
        row background-color="primary.fill" testId="dark-row":
          text "Dark" testId="dark-text"
      column -exact-mode="tone=vivid":
        row background-color="primary.fill" testId="pin-row":
          text "Pinned" testId="pin-text"
      row border="2px solid ring" box-shadow="0px 1px 4px ring" background-image="linear-gradient(primary.fill, #000)" testId="compound":
        text "Compound"
"##;

/// Reads and writes from a child, through a `fn`, in an initializer, and with no reader at all.
const PARTS_APP: &str = r##"fn label(prefix: string) -> string:
  `${prefix} ${dial("hue")}`

fn twice() -> string:
  label("Hue") + label("!")

component App:
  state opened = dial("hue") + 1
  state zero = 0
  state failing = false
  derive ratio = failing ? zero / zero : 1
  action off(value: number):
    setDial("hue", value + 0.4)
  action broken:
    setDial("hue", 10)
    failing = true
  action nothing:
    setDial("hue", zero / zero)
  view:
    column background-color="bg.page" color="text.primary":
      input type="range" min=-100 max=1000 step=0.1 value=dial("hue") input=off aria-label="Hue" testId="hue"
      button "Broken" press=broken testId="broken"
      button "Nothing" press=nothing testId="nothing"
      for at in [30, 200] key=at:
        Swatch(at=at)
      row background-color=(opened > 0 ? "primary.fill" : "plain") testId="row":
        text twice() testId="text"
      text `${opened}` testId="opened"
      text `${ratio}` testId="ratio"

component Swatch:
  props
    at: number
  action choose:
    setDial("hue", at)
  view:
    button label(at.toString()) press=choose testId=`swatch-${at}`
"##;

const SILENT_APP: &str = r##"component App:
  action green:
    setDial("hue", 120)
  view:
    column background-color="bg.page" color="text.primary":
      button "Green" press=green testId="green"
      row background-color="primary.fill" testId="row":
        text "No reader" testId="text"
"##;

const ROUTED_APP: &str = r##"routes nav:
  home "/" Home
  about "/about" About

component App:
  action show:
    nav = push(nav, path("about"))
  view:
    column background-color="bg.page" color="text.primary":
      button "About" press=show testId="about"
      outlet

component Home:
  action pick(value: number):
    setDial("hue", value)
  view:
    column:
      input type="range" min=0 max=360 step=1 value=dial("hue") input=pick aria-label="Hue" testId="hue"

component About:
  view:
    row background-color="primary.fill" testId="row":
      text "About" testId="text"
"##;

/// The browser can refuse the history entry after the page has the step's look, and leaving
/// the field sets the dial within the turn that leaves the route.
const DEPARTING_APP: &str = r##"routes nav:
  home "/" Home
  about "/about" About

component App:
  action green:
    setDial("hue", 120)
    nav = push(nav, path("about"))
  action show:
    nav = push(nav, path("about"))
  view:
    column background-color="bg.page" color="text.primary":
      text `Hue ${dial("hue")}` testId="text"
      button "Green" press=green testId="green"
      button "About" press=show testId="about"
      outlet

component Home:
  state name = ""
  action typed(value: string):
    name = value
  action left:
    setDial("hue", 30)
  view:
    column:
      input value=name input=typed blur=left aria-label="Name" testId="name"

component About:
  view:
    row background-color="primary.fill" testId="row":
      text "About"
"##;

/// `(l, c0, c1, peak, n, offset)` of a colour in each form a token can have.
const FORMS: [(f64, f64, f64, f64, u8, f64); 7] = [
    (0.6, 0.1, 0.0, 0.0, 1, 0.0),
    (0.985, 0.005, 0.0, 0.0, 1, 0.0),
    (0.17, 0.015, 0.0, 0.0, 1, 60.0),
    (0.45, 0.08, 0.0, 0.0, 1, -60.0),
    (0.54, 0.11, 0.1, 295.0, 3, 0.0),
    (0.8, 0.1, -0.05, 100.0, 1, 0.0),
    (0.35, 0.05, 0.04, 20.0, 8, 60.0),
];

/// A design and an app with a row for each form, and the colour of each at
/// every hue as the design's check computes it: null outside sRGB.
fn forms() -> (String, String, serde_json::Value) {
    let head = DESIGN.split("  bg.page").next().unwrap();
    let mut design = head.to_owned();
    let mut rows = String::new();
    let mut expected = Vec::new();
    for (i, (l, c0, c1, peak, n, offset)) in FORMS.into_iter().enumerate() {
        let formula = Formula {
            l,
            a: 1.0,
            c0,
            c1,
            peak,
            n,
            hue: Hue::Own(offset),
        };
        let text = formula.css("hue").replace("var(--exact-dial-hue)", "hue");
        writeln!(design, "  form.n{i} = {text}  scheme=fixed").unwrap();
        writeln!(
            rows,
            "      row height=8 background-color=\"form.n{i}\" testId=\"form-{i}\""
        )
        .unwrap();
        let at = |hue| {
            let colour = formula.at(f64::from(hue));
            let c = colour.srgb8();
            colour.in_srgb().then_some([c.r, c.g, c.b])
        };
        expected.push((0..=360).map(at).collect::<Vec<_>>());
    }
    let app = format!(
        r##"component App:
  action pick(value: number):
    setDial("hue", value)
  view:
    column:
      input type="range" min=0 max=360 step=1 value=dial("hue") input=pick aria-label="Hue" testId="hue"
{rows}"##
    );
    (design, app, serde_json::json!(expected))
}

/// 1,000 rows, each with two colours that follow the dial.
const CROWD_APP: &str = r##"data TENS: number[] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]

component App:
  action pick(value: number):
    setDial("hue", value)
  view:
    column background-color="bg.page" color="text.primary":
      input type="range" min=0 max=360 step=1 value=dial("hue") input=pick aria-label="Hue" testId="hue"
      for a in TENS key=a:
        for b in TENS key=b:
          for c in TENS key=c:
            row background-color="primary.fill" color="primary.on-fill" testId=`row-${a}${b}${c}`:
              text "Row"
"##;

/// The sites that `run-time-dial-browser.test.mjs` opens.
#[test]
#[ignore = "browser publications"]
fn run_time_dial_publications() {
    let out = PathBuf::from(std::env::var_os("EXACT_DIAL_OUT").unwrap());
    let temp = tempfile::tempdir().unwrap();
    let (forms, forms_app, expected) = forms();
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("forms.json"), expected.to_string()).unwrap();
    for (name, design, contract) in [
        ("plain", DESIGN, APP),
        ("modes", MODES, MODES_APP),
        ("parts", DESIGN, PARTS_APP),
        ("silent", DESIGN, SILENT_APP),
        ("routed", DESIGN, ROUTED_APP),
        ("departing", DESIGN, DEPARTING_APP),
        ("forms", &forms, &forms_app),
        ("crowd", DESIGN, CROWD_APP),
    ] {
        let source = app(&temp.path().join(name), design, contract);
        for development in [false, true] {
            let site = out.join(format!("{name}-{development}"));
            publish(&source, &site, development, None);
        }
    }
    let source = app(&temp.path().join("plain"), DESIGN, APP);
    let mut both = String::from("<!doctype html><meta charset=utf-8><link rel=icon href=data:,>");
    for root in ["left", "right"] {
        let fragment = publish(&source, &temp.path().join(root), false, Some(root));
        both += &format!("<section id=\"{root}\">{fragment}</section>");
    }
    std::fs::create_dir_all(out.join("fragments")).unwrap();
    std::fs::write(out.join("fragments/index.html"), both).unwrap();
    let embedded = exact_static_web::build_embed(
        &exact_static_web::Build {
            app: source,
            out: out.join("embed"),
            development: false,
            fragment: None,
        },
        &Default::default(),
    );
    assert_eq!(embedded.exit_code, 0, "{:?}", embedded.findings);
    for shadow in [true, false] {
        let name = if shadow { "shadow" } else { "light" };
        std::fs::create_dir_all(out.join(name)).unwrap();
        std::fs::write(
            out.join(name).join("index.html"),
            format!(r##"<!doctype html><meta charset=utf-8><link rel=icon href=data:,><section id="left"></section><section id="right"></section><script type="module">import {{mount}} from '/index.js';for(const id of ['left','right'])mount(document.getElementById(id),{{shadow:{shadow}}});document.body.dataset.ready='';</script>"##),
        )
        .unwrap();
    }
}

//! Pictures, symbols and drawings in the painted window (LLP 1271.003).
#![cfg(feature = "standard")]
#[path = "../../../linux/tests/photos/large.rs"]
mod large;
mod support;
use exact_linux::frame::Grid;
use exact_windows::Display;
use exact_windows_api::{describe, encode, Art, Runner};
use exact_windows_app::{check, Standard};
use large::{framed, jpeg, near, padded, striped, turned, TURNED};
use std::path::Path;
use support::*;

const GREEN: u32 = 0x008000;
const RED: u32 = 0xff0000;

#[test]
fn seeded_a_packed_picture_is_in_the_first_frame_at_its_own_size() {
    let source = r##"component App:
  state loads = 0
  state failures = 0
  state other = 0
  action loaded:
    loads = loads + 1
  action failed(reason: string):
    failures = failures + 1
  action bump:
    other = other + 1
  view:
    column width=200 align-items="start":
      image "assets/sample.png" testId="picture" load=loaded error=failed
      image "assets/sample.png" width=30 height=30 object-fit="contain" testId="fitted"
      text `${loads} ${failures} ${other}` testId="told"
      button press=bump testId="bump":
        text "Bump"
"##;
    let mut display = open(source);
    // Three bands of the test picture.
    assert_eq!(bounds(&display, "picture"), [0, 0, 40, 20]);
    assert_eq!(count(&display, "picture", RED), 400);
    // Fifteen rows of thirty, centred.
    assert_eq!(pixel(&display, 1, 21), 0xffffff);
    assert_ne!(pixel(&display, 1, 35), 0xffffff);
    assert_eq!(display.host.text("told").as_deref(), Some("1 0 0"));
    for _ in 0..2 {
        click(&mut display, "bump");
    }
    assert_eq!(display.host.text("told").as_deref(), Some("1 0 2"));
}

#[test]
fn seeded_a_picture_that_cannot_load_reports_one_error() {
    // Nothing listens on this port.
    let source = r##"component App:
  state address = "http://127.0.0.1:1/a.png"
  state failures = ""
  action failed(reason: string):
    failures = `${failures}${reason}.`
  action change:
    address = "http://127.0.0.1:1/b.png"
  view:
    column width=200 align-items="start":
      image `${address}` width=20 height=20 testId="picture" error=failed
      text failures testId="told"
      button press=change testId="change":
        text "Change"
"##;
    let (woke, wakes) = std::sync::mpsc::channel();
    let mut display = waking(source, move || woke.send(()).unwrap_or_default());
    let settle = |display: &mut Display<Standard>, told: &str| {
        while display.host.text("told").as_deref() != Some(told) {
            let limit = std::time::Duration::from_secs(20);
            wakes.recv_timeout(limit).expect("the picture's result");
            show(display);
        }
    };
    settle(&mut display, "error.");
    click(&mut display, "change");
    settle(&mut display, "error.error.");
}

#[test]
fn seeded_a_symbol_takes_its_size_from_font_and_its_colour_from_the_page() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column width=200 align-items="start" color="light-dark(#008000,#ff0000)":
      image "symbol:sf/star.fill" font-size=(on ? 40 : 20) testId="inherits"
      image "symbol:sf/star.fill" color="#0000ff" width=30 height=30 testId="own"
      button press=flip testId="flip":
        text "Flip"
"##;
    let mut display = open(source);
    let shape = |display: &Display<Standard>, name: &str| {
        let all = colours(display, bounds(display, name));
        all.iter().map(|(_, n)| *n).sum::<usize>() - count(display, name, 0xffffff)
    };
    assert_eq!(bounds(&display, "inherits"), [0, 0, 20, 20]);
    assert!(count(&display, "inherits", GREEN) > 10);
    assert!(count(&display, "own", 0x0000ff) > 20);
    let ink = shape(&display, "inherits");
    display.host.set_dark(true);
    show(&mut display);
    assert!(count(&display, "inherits", RED) > 10);
    assert_eq!(count(&display, "inherits", GREEN), 0);
    display.host.set_dark(false);
    show(&mut display);
    assert_eq!(shape(&display, "inherits"), ink);
    click(&mut display, "flip");
    assert_eq!(bounds(&display, "inherits"), [0, 0, 40, 40]);
}

#[test]
fn seeded_a_plain_button_fits_its_caption_and_symbol() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column width=200 align-items="start":
      button testId="text":
        text "Add"
      button testId="both":
        image "symbol:add"
        text "Add"
      button testId="after":
        text "Add"
        image "symbol:add"
      button testId="blank":
        text (on ? "New" : "")
        image "symbol:add"
        text "Add"
      button testId="icon" aria-label="Add one":
        image "symbol:add"
      button press=flip testId="long":
        text "A much longer caption"
"##;
    let display = open(source);
    let width = |name| bounds(&display, name)[2];
    assert_eq!(width("both"), width("text") + 16);
    assert!(width("long") > 2 * width("text"));
    // The caption is dark in both. The symbol adds its strokes on the left.
    let dark = |area| {
        let all = colours(&display, area);
        let ink = all.iter().filter(|(colour, _)| colour & 0xff < 0x60);
        ink.map(|(_, count)| count).sum::<usize>()
    };
    let (both, text) = (bounds(&display, "both"), bounds(&display, "text"));
    assert!(dark(both) > dark(text) + 20);
    let [x, y, w, h] = bounds(&display, "icon");
    let marks = |x, w| dark([x, y + 4, w, h - 8]);
    assert_eq!(marks(x + 4, w / 2 - 4), marks(x + w / 2, w / 2 - 4));
    assert!(marks(x + 4, w / 2 - 4) > 10);
    // The symbol stays on its side of the text.
    let columns = |name| {
        let [x, y, w, h] = bounds(&display, name);
        let ink = |at| dark([at, y + 4, 1, h - 8]);
        let all: Vec<_> = (x + 4..x + w - 4).map(ink).collect();
        let from = all.iter().position(|&n| n > 0).unwrap();
        let to = all.iter().rposition(|&n| n > 0).unwrap();
        all[from..=to].to_vec()
    };
    let icon = columns("icon");
    assert!(columns("both").starts_with(&icon));
    assert!(columns("blank").starts_with(&icon));
    assert!(columns("after").ends_with(&icon));
}

#[test]
fn a_button_keeps_the_width_of_the_longest_title_it_names() {
    let mut display = open(
        r##"component App:
  state shown = false
  action flip:
    shown = !shown
  view:
    column width=300 align-items="start":
      button (shown ? "Hide" : "Reveal character") press=flip testId="kept" -exact-sizing-titles=["Hide", "Reveal character"]
      button (shown ? "Hide" : "Reveal character") testId="plain"
"##,
    );
    let long = bounds(&display, "kept")[2];
    assert_eq!(long, bounds(&display, "plain")[2]);
    click(&mut display, "kept");
    assert_eq!(bounds(&display, "kept")[2], long);
    assert!(bounds(&display, "plain")[2] < long);
}

#[test]
fn seeded_a_symbol_in_a_dark_button_uses_the_dark_colour() {
    let source = r##"component App:
  view:
    column width=200 align-items="start":
      button testId="icon" aria-label="Add one":
        image "symbol:sf/star.fill" -exact-tint-color="light-dark(#008000,#ff0000)"
"##;
    let mut display = open(source);
    assert!(count(&display, "icon", GREEN) > 10);
    display.host.set_dark(true);
    show(&mut display);
    assert!(count(&display, "icon", RED) > 10);
}

#[test]
fn seeded_state_recolours_one_drawing_and_leaves_its_neighbour() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column width=200 align-items="start":
      for i in range(2) key=i:
        svg width=24 height=24 viewBox="0 0 24 24" fill=(on && i == 1 ? "red" : "green") testId=`mark-${i}`:
          path d="M4 4H20V20H4Z"
      row color="AccentColor":
        svg width=24 height=24 viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width=2 testId="accent":
          path d="M2 12H22"
      button press=flip testId="flip":
        text "Flip"
"##;
    let mut display = open(source);
    assert_eq!(count(&display, "mark-0", GREEN), 256);
    assert_eq!(count(&display, "mark-1", GREEN), 256);
    assert_eq!(count(&display, "accent", 0xffffff), 24 * 24 - 40);
    click(&mut display, "flip");
    assert_eq!(count(&display, "mark-0", GREEN), 256);
    assert_eq!(count(&display, "mark-1", RED), 256);
}

#[test]
fn seeded_a_package_without_a_picture_is_refused() {
    let source = r##"component App:
  view:
    column:
      image "assets/sample.png" testId="picture"
"##;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let plan = contract::compile(source).unwrap();
    let bytes = encode(&describe(&root, false).unwrap(), &plan, &Art::default()).unwrap();
    let error = check(&bytes, Runner::Standard).err().unwrap();
    assert!(error.contains("assets/sample.png"), "{error}");
}

#[test]
fn seeded_a_symbol_shows_everywhere_in_the_window_at_every_scale() {
    let source = r##"component App:
  view:
    column width=400 align-items="end":
      image "symbol:sf/star.fill" color="#0000ff" width=30 height=30 testId="far"
"##;
    let display = open(source);
    /// A window at twice the usual scale.
    struct Double;
    impl exact_windows::paint::Native for Double {
        fn grid(&self) -> Grid {
            Grid::new(SIZE, (SIZE.0 * 2, SIZE.1 * 2))
        }
    }
    let ink = |frame: &exact_windows::Frame| {
        let blue = |p: &&u32| **p == 0xff0000ff;
        frame.pixels.iter().filter(blue).count()
    };
    let small = ink(&display.host.presented().unwrap().frame);
    assert!(small > 100, "{small}");
    let painted = display
        .host
        .stage_native(Vec::new(), &mut Double, |_| Default::default());
    let large = ink(&painted.frame);
    assert!(large > small * 3, "{large} after {small}");
}

/// Open a page whose package holds `photo` as `assets/photo.jpg`, in a box that grows.
fn photo_page(photo: &[u8], source: &str) -> Page {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    std::fs::write(root.path().join("assets/photo.jpg"), photo).unwrap();
    let app = describe(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images"),
        false,
    );
    let plan = contract::compile(&PHOTO.replace("SOURCE", source)).unwrap();
    Page::open(|wake| launch(root.path(), app.unwrap(), plan, None, wake))
}

const PHOTO: &str = r##"component App:
  state wide = false
  state told = ""
  action loaded:
    told = `${told}loaded.`
  action failed(reason: string):
    told = `${told}${reason}.`
  action grow:
    wide = true
  view:
    column align-items="start":
      button press=grow testId="grow":
        text "Grow"
      image "SOURCE" width=(wide ? 2000 : 80) height=(wide ? 1500 : 60) testId="photo" load=loaded error=failed
      text `told ${told}` testId="told"
"##;

fn corners_are(display: &Display<Standard>, expected: [[u8; 3]; 4], of: &str) {
    let [x, y, w, h] = bounds(display, "photo");
    let ends = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    for ((dx, dy), corner) in ends.into_iter().zip(expected) {
        let [_, r, g, b] = pixel(display, x + dx, y + dy).to_be_bytes();
        assert!(near([r, g, b], corner), "{of} at {dx},{dy}: {r},{g},{b}");
    }
}

#[test]
fn seeded_a_phones_photo_shows_upright_from_the_package_and_the_network() {
    let photo = jpeg(4000, 3000);
    for (orientation, corners) in (1..).zip(TURNED) {
        let bytes = turned(&photo, orientation);
        let web = serve(bytes.clone());
        for source in ["assets/photo.jpg", web.as_str()] {
            let mut page = photo_page(&bytes, source);
            page.says("told loaded.");
            show(&mut page.display);
            corners_are(&page.display, corners, &format!("{source} {orientation}"));
            assert_eq!(page.display.host.text("told").unwrap(), "told loaded.");
        }
    }
}

#[test]
fn seeded_a_photo_keeps_the_size_of_its_file_in_the_layout() {
    let source = PHOTO.replace(
        "width=(wide ? 2000 : 80) height=(wide ? 1500 : 60) ",
        "width=80 ",
    );
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    std::fs::write(
        root.path().join("assets/photo.jpg"),
        turned(&jpeg(4000, 3000), 6),
    )
    .unwrap();
    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let plan = contract::compile(&source.replace("SOURCE", "assets/photo.jpg")).unwrap();
    let mut page = Page::open(|wake| {
        launch(
            root.path(),
            describe(&apps, false).unwrap(),
            plan,
            None,
            wake,
        )
    });
    page.says("told loaded.");
    let [_, _, w, h] = bounds(&page.display, "photo");
    assert_eq!((w, h), (80, 107));
}

#[test]
fn seeded_a_picture_over_the_limit_reports_the_reason_once() {
    let photo = jpeg(4000, 3000);
    for (bytes, limit) in [
        (framed(&photo, 0xc0, 9000, 9000), "64 megapixels"),
        (framed(&photo, 0xc2, 4000, 3000), "and 4 megapixels"),
        (padded(&photo, 33 << 20), "larger than 32 MiB"),
    ] {
        let mut page = photo_page(&jpeg(8, 8), &serve(bytes));
        page.says(limit);
        for _ in 0..3 {
            show(&mut page.display);
        }
        let told = page.display.host.text("told").unwrap();
        assert_eq!(told.matches(limit).count(), 1, "{told}");
        assert!(!told.contains("loaded"));
    }
}

#[test]
fn seeded_a_photo_gets_more_pixels_when_its_box_grows() {
    let photo = striped(4000, 3000);
    for source in ["assets/photo.jpg", &serve(photo.clone())] {
        let mut page = photo_page(&photo, source);
        page.says("told loaded.");
        show(&mut page.display);
        click(&mut page.display, "grow");
        sharpens(&mut page, source);
        assert_eq!(page.display.host.text("told").unwrap(), "told loaded.");
    }
}

#[test]
fn seeded_a_photo_stays_when_its_larger_picture_cannot_load() {
    let photo = jpeg(4000, 3000);
    let (asked, requests) = std::sync::mpsc::channel();
    let web = serve_each(move |turn| {
        asked.send(turn).unwrap();
        if turn == 0 {
            photo.clone()
        } else {
            b"gone".to_vec()
        }
    });
    let mut page = photo_page(&jpeg(8, 8), &web);
    page.says("told loaded.");
    show(&mut page.display);
    while page.woken.try_recv().is_ok() {}
    click(&mut page.display, "grow");
    let limit = std::time::Duration::from_secs(20);
    assert_eq!(requests.recv_timeout(limit), Ok(0));
    assert_eq!(requests.recv_timeout(limit), Ok(1));
    page.woken.recv_timeout(limit).unwrap();
    // A picture that wanted more again would ask at once.
    while page.woken.recv_timeout(limit / 100).is_ok() {
        send(&mut page.display, exact_windows::Input::Tick);
        show(&mut page.display);
    }
    assert!(requests.try_recv().is_err());
    let [x, y, ..] = bounds(&page.display, "photo");
    let [_, r, g, b] = pixel(&page.display, x, y).to_be_bytes();
    assert!(near([r, g, b], TURNED[0][0]), "{r},{g},{b}");
    assert_eq!(page.display.host.text("told").unwrap(), "told loaded.");
}

#[test]
fn seeded_a_photo_of_any_shape_or_length_settles_when_its_box_grows() {
    const MIB: usize = 1 << 20;
    for (photo, of) in [
        (jpeg(9000, 400), "a panorama below 4 megapixels"),
        (padded(&jpeg(2400, 1600), 9 * MIB), "a file above 8 MiB"),
        (padded(&jpeg(4000, 3000), 20 * MIB), "a photo above both"),
    ] {
        let (asked, requests) = std::sync::mpsc::channel();
        let web = serve_each(move |turn| {
            asked.send(turn).unwrap();
            photo.clone()
        });
        let mut page = photo_page(&jpeg(8, 8), &web);
        page.says("told loaded.");
        show(&mut page.display);
        click(&mut page.display, "grow");
        let quiet = std::time::Duration::from_secs(1);
        while page.woken.recv_timeout(quiet).is_ok() {
            send(&mut page.display, exact_windows::Input::Tick);
            show(&mut page.display);
            // One before the page has drawn the box, and one for each of its two sizes.
            assert!(
                requests.try_iter().all(|turn| turn < 3),
                "{of} never settles"
            );
        }
        assert_eq!(page.display.host.text("told").unwrap(), "told loaded.");
    }
}

//! What the uniform renderer draws is where the host's view says things are (LLP 1172.023.007 D16).
mod device;

use device::{adb, pick_available_device, repo_root, InstalledApk, TempStage};
use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

const PKG: &str = "org.exact.uniformprobe";
const DUMP: &str = "/sdcard/exact-uniform-probe.xml";
/// A button that its author did not style, on white.
const FACE: [u8; 3] = [239; 3];
const PURPLE: [u8; 3] = [128, 0, 128];
const GOLD: [u8; 3] = [255, 204, 0];
/// The last row of the list, with a text field in it.
const FIELD: &str = "        row height=40 flex-shrink=0 background-color=\"#ffcc00\":
          input value=\"Ada\" readonly=true width=120 aria-label=\"Name\" color=\"#000000\" \
    background-color=\"#ffcc00\"\n";
const WEB: &str = "      iframe src=\"data:text/html,<body bgcolor=orange><span>Orange</span>\" \
    title=\"Web\" sandbox=\"\" width=\"100%\" height=100\n";

/// The left, top, right and bottom of the first element with each of these attributes, once Android's
/// accessibility describes one for all of them.
fn find<const N: usize>(serial: &str, attributes: [&str; N]) -> [[i32; 4]; N] {
    let bounds = |xml: &str, attribute: &str| {
        let node = xml.split("<node ").find(|node| node.contains(attribute))?;
        let bounds = node.split_once("bounds=\"[")?.1.split_once("]\"")?.0;
        let sides = bounds.replace("][", ",");
        let sides: Vec<i32> = sides.split(',').map(|side| side.parse().unwrap()).collect();
        <[i32; 4]>::try_from(sides).ok()
    };
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        adb(serial, &["shell", "uiautomator", "dump", DUMP]);
        let (_, xml, _) = adb(serial, &["shell", "cat", DUMP]);
        let found = attributes.map(|attribute| bounds(&xml, attribute));
        if found.iter().all(Option::is_some) {
            return found.map(Option::unwrap);
        }
        assert!(Instant::now() < end, "{attributes:?} in {xml}");
    }
}

fn tap(serial: &str, id: &str) {
    let [[left, top, right, bottom]] = find(serial, [&format!("{PKG}:id/{id}\"")]);
    let [x, y] = [(left + right) / 2, (top + bottom) / 2].map(|at| at.to_string());
    assert!(
        adb(serial, &["shell", "input", "tap", &x, &y]).0,
        "tap {id}"
    );
}

struct Screen {
    width: usize,
    pixels: Vec<u8>,
}

impl Screen {
    fn take(serial: &str) -> Self {
        let taken = Command::new("adb")
            .args(["-s", serial, "exec-out", "screencap"])
            .output();
        let raw = taken.expect("run adb").stdout;
        let side = |at: usize| u32::from_le_bytes(raw[at..at + 4].try_into().unwrap()) as usize;
        let (width, height) = (side(0), side(4));
        // Before the pixels is a header of 12 or 16 bytes.
        Self {
            width,
            pixels: raw[raw.len() - width * height * 4..].to_vec(),
        }
    }

    fn at(&self, x: i32, y: i32) -> [u8; 3] {
        let at = (y as usize * self.width + x as usize) * 4;
        self.pixels[at..at + 3].try_into().unwrap()
    }
}

/// The page around each text has its colour, and there is ink where the text is.
fn check<const N: usize>(serial: &str, texts: [(&str, [u8; 3]); N]) {
    let attributes = texts.map(|(words, _)| format!("text=\"{words}\""));
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let places = find(serial, attributes.each_ref().map(String::as_str));
        let screen = Screen::take(serial);
        let mut wrong = vec![];
        for ((words, colour), [left, top, right, bottom]) in texts.into_iter().zip(places) {
            let beside = screen.at(right + 8, (top + bottom) / 2);
            if beside != colour {
                wrong.push(format!("beside {words} is {beside:?} and not {colour:?}"));
            }
            let mut inside = (top..bottom).flat_map(|y| (left..right).map(move |x| [x, y]));
            if inside.all(|[x, y]| screen.at(x, y) == colour) {
                wrong.push(format!("{words} has no ink"));
            }
        }
        if wrong.is_empty() {
            return;
        }
        assert!(Instant::now() < end, "{wrong:?}");
    }
}

#[test]
#[ignore = "builds an APK and drives it on an Android emulator"]
fn the_drawing_is_where_the_host_says() {
    let (serial, root) = (pick_available_device(), repo_root());
    let serial = serial.as_str();
    let stage = TempStage::new("exact-uniform");
    let app = stage.path().join("app");
    fs::create_dir_all(app.join("assets/fonts")).unwrap();
    let shared = root.join("apple/tool/tests/uniform/app.contract");
    // The page that opens is the last of the file. It has a web page too, beneath the canvas.
    let page = fs::read_to_string(shared).unwrap() + WEB;
    let blue = "          text \"Blue\"\n";
    assert_eq!(page.matches(blue).count(), 1);
    let page = page.replace(blue, &format!("{blue}{FIELD}"));
    // One text is in a font of the app.
    let font = root.join("uniform/text/fonts/InterVariable.ttf");
    fs::copy(font, app.join("assets/fonts/Own.ttf")).unwrap();
    let own = page.replace(
        "text \"Purple\"",
        "text \"Purple\" font-family=\"Own, serif\"",
    );
    assert_ne!(own, page);
    let page = format!("font \"Own\" = \"assets/fonts/Own.ttf\"\n\n{own}");
    fs::write(app.join("app.contract"), page).unwrap();
    let manifest = format!(
        r#"{{"name":"Uniform","app":{{"name":"Uniform","id":"{PKG}"}},"renderer":"uniform"}}"#
    );
    fs::write(app.join("app.json"), manifest).unwrap();
    let apk = stage.path().join("app.apk");
    let build = Command::new(root.join("android/hybrid/build.sh"))
        .arg(&app)
        .arg("--out")
        .arg(&apk)
        .args(["--pkg", PKG, "--name", "Uniform", "--profile", "release"])
        .current_dir(&root)
        .status();
    assert!(build.unwrap().success());
    let _installed = InstalledApk {
        serial,
        pkg: PKG,
        dump: Some(DUMP),
    };
    let (done, out, why) = adb(serial, &["install", "-r", apk.to_str().unwrap()]);
    assert!(done, "{out}{why}");
    let activity = format!("{PKG}/exact.android.ExactActivity");
    assert!(adb(serial, &["shell", "am", "start", "-W", "-n", &activity]).0);

    let yellow = ("Yellow", [255, 255, 0]);
    let first = [
        ("Red", [255, 0, 0]),
        ("Green", [0, 255, 0]),
        yellow,
        ("Purple", PURPLE),
    ];
    check(serial, first);

    // A finger pulls the list past its start and holds it. Android stretches its rows.
    let [[_, top, ..], [_, below, ..]] = find(serial, ["text=\"Red\"", "text=\"Green\""]);
    let row = below - top;
    let ends = |screen: &Screen| {
        let x = screen.width as i32 * 9 / 10;
        (top..).find(|y| screen.at(x, *y) != [255, 0, 0]).unwrap() - top
    };
    assert_eq!(ends(&Screen::take(serial)), row);
    // What is over the list is not here.
    let x = Screen::take(serial).width / 10;
    let touch = |does: &str, y: i32| format!("input motionevent {does} {x} {}", top + y);
    let mut pull = vec![touch("DOWN", row / 2)];
    pull.extend((1..=10).map(|step| touch("MOVE", row / 2 + step * row / 2)));
    // One command, because a finger that rests before it moves can mean something else.
    assert!(adb(serial, &["shell", &pull.join(";")]).0);
    let stretched = ends(&Screen::take(serial));
    assert!(stretched > row + 2, "{stretched} and {row}");
    assert!(adb(serial, &["shell", &touch("UP", row / 2 + 5 * row)]).0);
    let end = Instant::now() + Duration::from_secs(5);
    while ends(&Screen::take(serial)) != row {
        assert!(Instant::now() < end, "it stays stretched");
    }

    // The list goes to its end, under what is over it.
    let [x, y, ..] = find(serial, ["text=\"Green\""])[0].map(|at| at.to_string());
    let up = (y.parse::<i32>().unwrap() - 300).to_string();
    for _ in 0..2 {
        adb(serial, &["shell", "input", "swipe", &x, &y, &x, &up, "300"]);
    }
    let ada = ("Ada", GOLD);
    let moved = [("Blue", [0, 0, 255]), ada, yellow, ("Purple", PURPLE)];
    check(serial, moved);

    // A dialog has a window of its own, and is drawn again when it opens again.
    for _ in 0..2 {
        tap(serial, "ask-button");
        check(serial, [("Cyan", [0, 255, 255])]);
        tap(serial, "done");
        check(serial, moved);
    }

    // What both pages show was drawn once, and is shown each time.
    for _ in 0..2 {
        tap(serial, "open");
        // The grey box has a transform.
        let grey = ("Grey", [128, 128, 128]);
        let web = ("Orange", [255, 165, 0]);
        check(serial, [grey, ("Back", FACE), web, ("Purple", PURPLE)]);
        tap(serial, "back");
        check(serial, [yellow, ("Purple", PURPLE)]);
    }
}

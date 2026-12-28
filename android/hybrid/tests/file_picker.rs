//! A file input from its button to the actions that hear the chosen files (LLP 1069.002 D4).
#![cfg(exact_native)]

mod wire;

use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, DEFAULT_VIEWPORT};

const APP: &str = r#"component App
  state log = ""
  state many = true
  state shown = true
  action choose
    showPicker("docs")
  action pickDay
    showPicker("day")
  action live(files: Picked[])
    log = log + " input " + files.length.toString()
  action receive(files: Picked[])
    log = log + files.map(file => " " + file.name + " " + file.type + " " + file.path + " " + file.size.toString()).join("")
  action stopped
    log = log + " cancelled"
  action failed(message: string)
    log = log + " " + message
  action single
    many = false
  action remove
    shown = false
  view
    column
      button "Import" press=choose testId="choose"
      button "Day" press=pickDay testId="pick-day"
      button "Single" press=single testId="single"
      button "Remove" press=remove testId="remove"
      if shown
        input type="file" id="docs" accept=".epub,image/*" multiple=many input=live change=receive cancel=stopped error=failed display="none" aria-label="Documents" testId="docs"
      input type="file" change=receive aria-label="Any" testId="any"
      input type="date" id="day" aria-label="Day" testId="day"
      text log testId="log"
"#;

fn boot() -> Result<Session, String> {
    let plan = contract::compile(APP).unwrap().encode();
    let insets = SafeAreaInsets::default();
    Session::boot(&plan, 1, DEFAULT_VIEWPORT, insets, FixedMeasure)
}

/// A build that leaves the picker out of an app gets an error, not a button that does nothing.
#[cfg(not(all(exact_file_input, exact_show_picker, exact_date_input)))]
#[test]
fn a_library_without_the_picker_refuses_the_app() {
    let error = boot().err().expect("the app needs its picker");
    let missing = if cfg!(not(exact_date_input)) {
        "exact_date_input"
    } else if cfg!(not(exact_file_input)) {
        "exact_file_input"
    } else {
        "exact_show_picker"
    };
    assert!(error.contains(missing), "{error}");
}

#[cfg(all(exact_file_input, exact_show_picker, exact_date_input))]
#[test]
fn a_file_input_opens_from_an_action_and_its_mount_hears_the_answer() {
    use exact_scene::NativeEvent;
    let mut session = boot().unwrap();
    let mut mirror = wire::Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let node = |mirror: &wire::Mirror, name: &str| mirror.any_by_test_id(name)[0];
    let press = |session: &mut Session, mirror: &mut wire::Mirror, name: &str| {
        let id = node(mirror, name);
        assert!(session.press(mirror.revision, id, mirror.nodes[&id].generation, 10));
        mirror.apply(&session.take_and_acknowledge_delta().unwrap())
    };

    // The host replaces the text, which is the `accept`, with the words of the button.
    let docs = node(&mirror, "docs");
    let any = &mirror.nodes[&node(&mirror, "any")];
    assert_eq!((any.kind, any.text.as_str(), any.file), (3, "", Some(0)));
    assert_ne!(any.flags & wire::PRESSABLE, 0);
    assert_eq!((any.text_color, any.background), (0xff0f172a, 0xfff1f5f9));
    assert!(any.frame[2] > 0. && any.frame[3] > 0.);
    let input = &mirror.nodes[&docs];
    assert_eq!(input.text, ".epub,image/*");
    assert_eq!(input.label, "Documents");
    assert_eq!(input.file.unwrap() & 32, 32, "several files");

    let day = node(&mirror, "day");
    for (button, input) in [("choose", docs), ("pick-day", day)] {
        assert_eq!(press(&mut session, &mut mirror, button).pickers, [input]);
        assert!(session.take_and_acknowledge_delta().is_none());
    }

    press(&mut session, &mut mirror, "single");
    let input = &mirror.nodes[&docs];
    assert_eq!(input.file.unwrap() & 32, 0, "one file");
    assert_eq!(input.text, ".epub,image/*", "the record is whole");

    // The host queues both events against the scene that it shows.
    let files = "app:/tmp/picked/a/0-one.epub\0one.epub\0application/epub+zip\03\0app:/tmp/picked/a/1-one.epub\0one.epub\0image/png\04";
    let generation = mirror.nodes[&docs].generation;
    let asked = mirror.revision;
    let mut answer = |generation, event: NativeEvent, value: &str| {
        session.native_event(asked, docs, generation, event as u32, value.into(), 20)
    };
    assert!(!answer(generation + 1, NativeEvent::ControlChange, files));
    assert!(!answer(
        generation,
        NativeEvent::ControlChange,
        "app:/tmp/picked/../x\0x\0a/b\01"
    ));
    assert!(answer(generation, NativeEvent::ControlInput, files));
    assert!(answer(generation, NativeEvent::ControlChange, files));
    assert!(answer(generation, NativeEvent::FileCancel, ""));
    assert!(answer(generation, NativeEvent::FileError, ""));
    let any = node(&mirror, "any");
    let any_generation = mirror.nodes[&any].generation;
    let error = NativeEvent::FileError as u32;
    assert!(
        !session.native_event(asked, any, any_generation, error, "".into(), 20),
        "without an action, the host says that the import failed"
    );
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(
        mirror.nodes[&node(&mirror, "log")].text,
        " input 2 one.epub application/epub+zip app:/tmp/picked/a/0-one.epub 3 one.epub image/png app:/tmp/picked/a/1-one.epub 4 cancelled copy-failed"
    );

    press(&mut session, &mut mirror, "remove");
    let late = session.native_event(
        mirror.revision,
        docs,
        generation,
        NativeEvent::ControlChange as u32,
        files.into(),
        30,
    );
    assert!(!late, "the input has gone");
}

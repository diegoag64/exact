//! `tabindex` without a window (LLP 1271.002 D6).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    tree::{Action, Kind},
    Display, Held,
    Input::*,
};
use exact_windows_app::Standard;
use support::*;

const NONE: Held = Held {
    control: false,
    alt: false,
    shift: false,
    meta: false,
};

fn page(body: &str) -> Display<Standard> {
    open(&format!(
        r##"component App:
  state log = ""
  state on = false
  state at = 0
  action hear(k: string):
    log = `${{log}}key:${{k}} `
  action move:
    at = -1
  action aim:
    focus("box")
  action check(what: string, checked: bool):
    log = `${{log}}${{what}} `
  view:
    column width=300:
      text log testId="log"
{body}"##
    ))
}

fn log(display: &Display<Standard>) -> String {
    let log = display.host.text("log").unwrap_or_default();
    log.trim_end().to_owned()
}

fn focused(display: &Display<Standard>) -> String {
    let node = display.host.focus();
    let meta = node.and_then(|node| display.host.companion().node(node));
    meta.and_then(|m| m.test_id.clone()).unwrap_or_default()
}

fn key(display: &mut Display<Standard>, name: &'static str) {
    send(display, Stroke(name, NONE, false));
    show(display);
}

fn tabs(display: &mut Display<Standard>, back: bool, count: usize) -> Vec<String> {
    let held = Held {
        shift: back,
        ..NONE
    };
    let step = |_| {
        send(display, Stroke("Tab", held, false));
        show(display);
        focused(display)
    };
    (0..count).map(step).collect()
}

#[test]
fn seeded_tab_takes_positive_indexes_first_and_skips_negative_ones() {
    let mut display = page(
        r##"      button "A" testId="a"
      box testId="box" tabindex=0 height=20
      button "Skip" testId="skip" tabindex=-1
      text "Words" testId="words" tabindex=0
      input testId="second" aria-label="Second" tabindex=2
      button "First" testId="first" tabindex=1
"##,
    );
    let order = ["first", "second", "a", "box", "words", "first"];
    assert_eq!(tabs(&mut display, false, 6), order);
    let back = ["words", "box", "a", "second", "first", "words"];
    assert_eq!(tabs(&mut display, true, 6), back);
    // From an element that Tab skips, it goes on from there.
    click(&mut display, "skip");
    assert_eq!(focused(&display), "skip");
    assert_eq!(tabs(&mut display, false, 1), ["words"]);
}

#[test]
fn seeded_the_index_of_a_link_in_a_paragraph_orders_it() {
    let mut display = page(
        r##"      button "A" testId="a"
      text tabindex=0 testId="paragraph":
        text "Read "
        text "one" href="/one" testId="one"
        text " or "
        text "two" href="/two" testId="two" tabindex=-1
        text " or "
        text "three" press=move role="button" testId="three" tabindex=1
"##,
    );
    let order = ["three", "a", "paragraph", "one", "three"];
    assert_eq!(tabs(&mut display, false, 5), order);
    click(&mut display, "two");
    assert_eq!(focused(&display), "two");
}

#[test]
fn seeded_tab_stops_at_a_scroll_view_before_what_is_in_it() {
    let mut display = page(
        r##"      scroll testId="pane" tabindex=0 height=60:
        button "In" testId="in"
        box height=400
      scroll testId="plain" height=20:
        button "Last" testId="last"
"##,
    );
    assert_eq!(tabs(&mut display, false, 3), ["pane", "in", "last"]);
    assert_eq!(tabs(&mut display, true, 2), ["in", "pane"]);
    key(&mut display, "ArrowDown");
    let shown = display.host.presented().unwrap();
    let offsets: Vec<_> = shown.scrollers.iter().map(|s| s.offset > 0.).collect();
    assert_eq!(offsets, [true, false]);
}

#[test]
fn seeded_an_index_that_follows_state_moves_the_stop() {
    let mut display = page(
        r##"      button "Move" testId="move" press=move
      box testId="box" tabindex=at height=20
      button "End" testId="end"
"##,
    );
    assert_eq!(tabs(&mut display, false, 3), ["move", "box", "end"]);
    click(&mut display, "move");
    assert_eq!(tabs(&mut display, false, 1), ["end"]);
}

#[test]
fn seeded_a_press_or_a_command_gives_a_box_the_keys() {
    let mut display = page(
        r##"      box testId="box" id="box" tabindex=-1 keydown=hear height=20
      button "Go" testId="go" press=aim
"##,
    );
    key(&mut display, "Enter");
    assert_eq!(log(&display), "");
    click(&mut display, "box");
    key(&mut display, "ArrowDown");
    click(&mut display, "go");
    key(&mut display, "Enter");
    assert_eq!(log(&display), "key:ArrowDown key:Enter");
}

#[test]
fn seeded_a_click_goes_through_a_focus_target_to_its_label() {
    let mut display = page(
        r##"      column tabindex=0 testId="around":
        label:
          text "Agree" testId="agree"
          input type="checkbox" checked=on change=check("box")
        label:
          text "Again" testId="again" tabindex=0
          input type="checkbox" checked=on change=check("again")
"##,
    );
    let [x, y, w, h] = bounds(&display, "agree");
    press(&mut display, x + w / 2, y + h / 2);
    click(&mut display, "again");
    assert_eq!(log(&display), "box again");
}

#[test]
fn seeded_a_reader_finds_a_focused_box_without_a_name() {
    let mut display = page("      box testId=\"box\" tabindex=0 height=20\n      box height=20\n");
    let watch = display.targets().watch();
    send(&mut display, Expose);
    let groups = |tree: &exact_windows::tree::Tree| {
        let groups = tree.items.iter().filter(|e| e.kind == Kind::Group);
        groups
            .map(|e| (e.id, e.focusable, e.focused))
            .collect::<Vec<_>>()
    };
    let before = groups(&watch.tree());
    assert!(matches!(before[..], [(_, true, false)]), "{before:?}");
    let message = display.targets().act(before[0].0, Action::Focus);
    display.deliver(message, |frame, _| Ok(frame)).unwrap();
    show(&mut display);
    assert_eq!(focused(&display), "box");
    assert!(groups(&watch.tree())[0].2);
}

#[test]
fn seeded_the_arrows_of_a_list_box_move_its_one_stop() {
    let mut display = open(
        r##"component App:
  state active = "apple"
  state picked = ""
  action pick(fruit: string):
    picked = fruit
  action move(k: string, e: KeyboardEvent):
    if k == "ArrowDown" || k == "ArrowUp":
      preventDefault()
      let next = active == "apple" ? "banana" : "apple"
      active = next
      focus(next)
  view:
    column:
      column role="listbox" aria-label="Fruits" keydown=move:
        row id="apple" testId="apple" role="option" tabindex=(active == "apple" ? 0 : -1) press=pick("apple"):
          text "Apple"
        text "Banana" id="banana" testId="banana" role="option" tabindex=(active == "banana" ? 0 : -1) press=pick("banana")
      button "Next" testId="next"
      text picked testId="log"
"##,
    );
    assert_eq!(tabs(&mut display, false, 3), ["apple", "next", "apple"]);
    key(&mut display, "ArrowDown");
    assert_eq!(focused(&display), "banana");
    key(&mut display, "Enter");
    assert_eq!(log(&display), "banana");
    assert_eq!(tabs(&mut display, false, 2), ["next", "banana"]);
}

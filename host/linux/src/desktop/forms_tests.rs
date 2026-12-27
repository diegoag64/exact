use super::super::layers::tests::{in_window, labelled, Hand};
use super::*;
use std::time::Duration;

const SEEK: &str = r#"component App:
  state page = 2
  state saved = 2
  state inputs = 0
  state changes = 0
  state trail = ""
  state left = 0
  action preview(n: number):
    page = n
    inputs = inputs + 1
  action commit(n: number):
    saved = n
    changes = changes + 1
    trail = trail + "saved "
  action begin(e: PointerEvent):
    trail = trail + (e.buttons == 1 && e.pointerType == "mouse" ? "begin " : "? ")
    left = e.clientX - e.offsetX
  action finish(e: PointerEvent):
    trail = trail + (e.buttons == 0 ? "finish " : "? ")
  action cancel:
    trail = trail + "cancel "
    page = saved
  action back:
    page = 1
  view:
    column width=300 height=200:
      input type="range" min=1 max=5 value=page pointerdown=begin pointerup=finish pointercancel=cancel input=preview change=commit disabled=(page == 5) aria-label="Page" margin-left=20 width=260 height=40
      button press=back "Back"
      text `Page ${page}, saved ${saved}`
      text `${inputs} inputs, ${changes} changes`
      text `Heard ${trail}from ${left}`
"#;

fn slider(root: &Widget) -> Option<gtk4::Scale> {
    let children = std::iter::successors(root.first_child(), |w| w.next_sibling());
    root.downcast_ref()
        .cloned()
        .or_else(|| children.into_iter().find_map(|child| slider(&child)))
}

/// Move the pointer over a page of the slider, and press or release the button there.
async fn point(hand: &Hand, page: f64, then: &[&str]) {
    let slider = slider(hand.0.upcast_ref()).unwrap();
    let (trough, (start, end)) = (slider.range_rect(), slider.slider_range());
    let thumb = f64::from(end - start);
    let x =
        f64::from(trough.x()) + thumb / 2. + (page - 1.) / 4. * (f64::from(trough.width()) - thumb);
    let y = f64::from(trough.y() + trough.height() / 2);
    let at = gtk4::graphene::Point::new(x as f32, y as f32);
    let at = slider.compute_point(&hand.0, &at).unwrap();
    let (dx, dy) = hand.0.surface_transform();
    let [x, y] = [at.x() + dx as f32, at.y() + dy as f32].map(|v| (v.round() as i32).to_string());
    hand.run(&[&["mousemove", "--window", "%1", &x, &y], then].concat())
        .await;
}

async fn use_slider() {
    let hand = Hand::opened("Page 2, saved 2").await;
    // A drag that comes back to its value ends without a change.
    point(&hand, 2., &["mousedown", "1"]).await;
    hand.shows("Heard begin from 20").await;
    point(&hand, 4., &[]).await;
    hand.shows("Page 4, saved 2").await;
    point(&hand, 2., &["mouseup", "1"]).await;
    hand.shows("Heard begin finish from 20").await;
    hand.shows("Page 2, saved 2").await;
    hand.shows("2 inputs, 0 changes").await;
    // Any other drag commits once, without another input. A step within one stop is no input.
    point(&hand, 2., &["mousedown", "1"]).await;
    point(&hand, 2.2, &[]).await;
    point(&hand, 4.2, &["mouseup", "1"]).await;
    hand.shows("Page 4, saved 4").await;
    hand.shows("3 inputs, 1 changes").await;
    hand.shows("Heard begin finish begin finish saved from 20")
        .await;
    // A key moves and commits at once, and is no press.
    hand.key("Left").await;
    hand.shows("Page 3, saved 3").await;
    hand.shows("4 inputs, 2 changes").await;
    // Page 5 disables the slider under the pointer, which cancels the drag.
    point(&hand, 3., &["mousedown", "1"]).await;
    point(&hand, 5., &[]).await;
    let ends = "Heard begin finish begin finish saved saved begin cancel from 20";
    hand.shows(ends).await;
    hand.shows("Page 3, saved 3").await;
    point(&hand, 5., &["mouseup", "1"]).await;
    hand.click("1", "Back").await;
    hand.shows("Page 1, saved 3").await;
    hand.shows(ends).await;
    hand.shows("5 inputs, 2 changes").await;
    assert_eq!(slider(hand.0.upcast_ref()).unwrap().value(), 1.);
    // GTK also drags with the other buttons. The app hears the value and no pointer.
    for (button, to, counts) in [("2", 2., "6 inputs, 3"), ("3", 3., "7 inputs, 4")] {
        point(&hand, to - 1., &["mousedown", button]).await;
        point(&hand, to, &["mouseup", button]).await;
        hand.shows(&format!("Page {to}, saved {to}")).await;
        hand.shows(&format!("{counts} changes")).await;
    }
    point(&hand, 3., &["mousedown", "1"]).await;
    point(&hand, 4., &["mouseup", "1"]).await;
    hand.shows("8 inputs, 5 changes").await;
    let ends = ends.replace("cancel", "cancel saved saved begin finish saved");
    hand.shows(&ends).await;
    hand.0.close();
}

async fn hide_slider() {
    let hand = Hand::opened("Page 2, saved 2").await;
    point(&hand, 2., &["mousedown", "1"]).await;
    point(&hand, 5., &[]).await;
    hand.shows("Heard begin cancel from 20").await;
    hand.shows("Page 2, saved 2").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_slider_tells_a_drag_and_commits_another_value_in_a_real_window() {
    let name = "forms::tests::a_slider_tells_a_drag_and_commits_another_value_in_a_real_window";
    in_window(name, contract::compile(SEEK).unwrap(), use_slider());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_slider_that_the_app_hides_cancels_its_drag_in_a_real_window() {
    let name = "forms::tests::a_slider_that_the_app_hides_cancels_its_drag_in_a_real_window";
    let hides = r#"display=(page == 5 ? "none" : "flex")"#;
    let plan = contract::compile(&SEEK.replace("disabled=(page == 5)", hides)).unwrap();
    in_window(name, plan, hide_slider());
}

const PAGE: &str = r#"component App:
  state rtl = true
  state level = 25
  state loud = true
  state size = "s"
  state french = false
  action turn:
    rtl = !rtl
  action rename:
    french = !french
  action swap:
    size = (size == "s" ? "l" : "s")
  action slide(v: number):
    level = v
  action hear(v: bool):
    loud = v
  action pick(v: string):
    size = v
  view:
    column width=400 padding=20 gap=20:
      row gap=8:
        button "Turn" press=turn width=100
        button "Rename" press=rename width=100
        button "Swap" press=swap width=100
      column width=300 gap=20 align-items="center" direction=(rtl ? "rtl" : "ltr"):
        input type="range" min=0 max=100 step=25 value=level input=slide aria-label="Level" width=300 height=30
        progress value=0.25 aria-label="Load" width=300 height=20
        input type="checkbox" role="switch" checked=loud change=hear aria-label="Loud"
        select value=size change=pick aria-label="Size" width=120:
          option (french ? "Petit" : "Small") value="s"
          option "A size wider than its button" value="l"
      text `Level ${level} ${loud} ${size}`
"#;

/// The first part of `widget` with this name in GTK's style sheets.
fn part(widget: &Widget, name: &str) -> Option<Widget> {
    if widget.css_name() == name {
        return Some(widget.clone());
    }
    std::iter::successors(widget.first_child(), |w| w.next_sibling()).find_map(|w| part(&w, name))
}

/// The room to the left and to the right of `inner` in `outer`.
fn room(inner: &Widget, outer: &Widget) -> [f32; 2] {
    let b = inner.compute_bounds(outer).unwrap();
    [b.x(), outer.width() as f32 - b.x() - b.width()]
}

/// The left and right edge of `widget` in the window, also from the surface of a list.
fn edges(widget: &Widget) -> [f32; 2] {
    let native = widget.native().unwrap();
    let surface = native.surface().unwrap();
    let popup = surface.downcast_ref::<gdk::Popup>();
    let from = popup.map_or(0, |p| p.position_x()) as f32 + native.surface_transform().0 as f32;
    let b = widget.compute_bounds(&native).unwrap();
    [from + b.x(), from + b.x() + b.width()]
}

async fn until(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..250 {
        if ready() {
            return;
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    panic!("{what}");
}

async fn use_turned_controls() {
    let hand = Hand::opened("Level 25 true s").await;
    let root: &Widget = hand.0.upcast_ref();
    let find = |name: &str| part(root, name).unwrap_or_else(|| panic!("no {name}"));
    let (scale, bar, switch, select) = (
        find("scale"),
        find("progressbar"),
        find("switch"),
        find("dropdown"),
    );
    let list = part(&select, "popover").unwrap();
    // Whether a part lies in the right half of its control.
    let right = |name: &str, control: &Widget| {
        let [before, after] = room(&part(control, name).unwrap(), control);
        before > after
    };
    let words = |text| {
        let caption = labelled(&part(&select, "button").unwrap(), text);
        caption.map(|label| label.direction() == gtk4::TextDirection::Rtl)
    };
    let name = "A size wider than its button";
    for rtl in [true, false, true] {
        until("the controls turn", || {
            right("slider", &scale) == rtl
                && right("progress", &bar) == rtl
                && right("slider", &switch) != rtl
                && right("arrow", &select) != rtl
        })
        .await;
        assert_eq!(words("Small"), Some(rtl), "the shown option");
        // Another title and another choice change the caption that GTK keeps in the button.
        for (press, text) in [
            ("Rename", "Petit"),
            ("Swap", name),
            ("Rename", name),
            ("Swap", "Small"),
        ] {
            hand.click("1", press).await;
            until(press, || words(text).is_some()).await;
            assert_eq!(words(text), Some(rtl), "{press}");
        }

        // The far end of the track from where the scale starts.
        let far = |part: f32| if rtl { 1. - part } else { part };
        hand.click_in("1", &scale, far(0.75)).await;
        hand.shows("Level 75 true s").await;
        hand.key(if rtl { "Left" } else { "Right" }).await;
        hand.shows("Level 100 true s").await;
        hand.click_in("1", &scale, far(0.25)).await;
        hand.shows("Level 25 true s").await;

        hand.click_in("1", &switch, 0.5).await;
        hand.shows("Level 25 false s").await;
        until("the knob moves", || right("slider", &switch) == rtl).await;
        hand.click_in("1", &switch, 0.5).await;
        hand.shows("Level 25 true s").await;

        hand.click_in("1", &select, 0.5).await;
        until("the list opens", || list.is_mapped()).await;
        let content = part(&list, "contents").unwrap();
        let row = labelled(&list, name).unwrap();
        assert_eq!(row.direction() == gtk4::TextDirection::Rtl, rtl);
        assert!(content.width() > select.width());
        let [open, shown] = [edges(&content), edges(&select)];
        let near = |a: f32, b: f32| (a - b).abs() <= 2.;
        assert_eq!(near(open[0], shown[0]), !rtl, "{open:?} {shown:?}");
        assert_eq!(near(open[1], shown[1]), rtl, "{open:?} {shown:?}");
        hand.key("Escape").await;
        until("the list closes", || !list.is_mapped()).await;
        hand.click("1", "Turn").await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn controls_turn_with_the_page_in_a_real_window() {
    in_window(
        "forms::tests::controls_turn_with_the_page_in_a_real_window",
        contract::compile(PAGE).unwrap(),
        use_turned_controls(),
    );
}

const GOALS: &str = r#"component App:
  state goal = 15
  state wide = 300
  action widen:
    wide = wide == 300 ? 600 : 300
  view:
    column width=600 height=260:
      input type="range" min=5 max=25 step=5 list="goals" bind=goal aria-label="Minutes" width=300 height=40
      datalist id="goals":
        for n in ["25", "5", "10", "15", "15", "20"] key=n:
          option `${n} minutes` value=n
      input type="range" min=2 max=9 step=2 value=4 list="odd" aria-label="Odd" width=300 height=40
      datalist id="odd":
        option "2"
        option "4" disabled=true
        option "5"
        option value="6"
        option "8.0"
        option "9"
        option "30"
        option "many"
      input type="range" min=0 max=100 value=50 list="dense" aria-label="Dense" width=wide height=40
      datalist id="dense":
        for n in range(51) key=n:
          option `${n * 2}`
      button "Widen" press=widen
      text `Goal ${goal}, ${wide} wide`
"#;

/// The middle of each part with this CSS name, across each slider.
fn parts(root: &Widget, name: &str) -> Vec<Vec<f32>> {
    fn walk(w: &Widget, name: &str, sliders: &mut Vec<Vec<f32>>) {
        if w.is::<gtk4::Scale>() {
            sliders.push(Vec::new());
        }
        if w.css_name() == name {
            let slider = w.ancestor(gtk4::Scale::static_type()).unwrap();
            let at = w.compute_bounds(&slider).unwrap();
            sliders.last_mut().unwrap().push(at.center().x());
        }
        for child in std::iter::successors(w.first_child(), |w| w.next_sibling()) {
            walk(&child, name, sliders);
        }
    }
    let mut sliders = Vec::new();
    walk(root, name, &mut sliders);
    sliders
}

async fn use_marks() {
    let hand = Hand::opened("Goal 15, 300 wide").await;
    let goal = slider(hand.0.upcast_ref()).unwrap();
    let shown = parts(hand.0.upcast_ref(), "indicator");
    let [five, odd, dense] = &shown[..] else {
        panic!("{shown:?}")
    };
    assert_eq!(five.len(), 5);
    let gaps: Vec<_> = five.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(
        gaps.iter().all(|gap| (gap - gaps[0]).abs() <= 1.),
        "{five:?}"
    );
    // The thumb stands over the mark of its value.
    let thumb = parts(goal.upcast_ref(), "slider")[0][0];
    assert!((thumb - five[2]).abs() <= 1., "{thumb} {five:?}");
    // The slider holds 2, 4, 6 and 8, and its app offers no 4.
    assert_eq!(odd.len(), 3);
    assert!(
        ((odd[2] - odd[1]) * 2. - (odd[1] - odd[0])).abs() <= 2.,
        "{odd:?}"
    );
    assert!(dense.is_empty());
    // The marks stay in the height that layout gives the slider.
    let (height, ..) = goal.measure(gtk4::Orientation::Vertical, 300);
    assert!(height <= 40, "{height}");
    // Enough room shows the crowded marks, and less hides them again.
    for (width, count) in [(600, 51), (300, 0)] {
        hand.click("1", "Widen").await;
        hand.shows(&format!("Goal 15, {width} wide")).await;
        assert_eq!(parts(hand.0.upcast_ref(), "indicator")[2].len(), count);
    }
    // A key moves by one step and reaches each value.
    goal.grab_focus();
    for (key, values) in [("Right", [20, 25].as_slice()), ("Left", &[20, 15, 10, 5])] {
        for value in values {
            hand.key(key).await;
            hand.shows(&format!("Goal {value}, 300 wide")).await;
        }
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_slider_marks_its_suggestions_in_a_real_window() {
    let name = "forms::tests::a_slider_marks_its_suggestions_in_a_real_window";
    in_window(name, contract::compile(GOALS).unwrap(), use_marks());
}

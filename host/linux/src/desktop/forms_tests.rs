use super::super::layers::tests::{in_window, Hand};
use super::*;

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

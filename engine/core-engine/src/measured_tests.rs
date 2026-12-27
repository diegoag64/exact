//! What an action reads of a scroller and of a range of text.
use super::*;
use crate::failure_tests::{Host, Op};
use exact_core_plan::{native_tables::NativeTables, StyleColumn};
use exact_engine_api::{ScrollMeasurement, ScrollMotion};
use exact_scene::Snapshot;

fn open(source: &str) -> Host {
    let viewport = Viewport {
        width: 320.,
        height: 640.,
        font: 16.,
    };
    let mut inputs = crate::failure_tests::test_host(viewport);
    let mac = cfg!(exact_host_appkit);
    inputs.column = match mac {
        true => StyleColumn::Mac,
        false => StyleColumn::Ios,
    };
    let mut links = exact_core_link::dynamic(inputs.column);
    links.native = Some(&NativeTables::UIKIT_TEST).filter(|_| !mac);
    let plan = contract::compile(source).unwrap();
    let mut host = Host {
        engine: CoreEngine::selected(&plan, 7, inputs, links).unwrap(),
        scene: Snapshot::default(),
        last: None,
    };
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    host
}

fn read(host: &mut Host) -> String {
    assert_eq!(host.apply(&Op::Press("look")), "(Queued, Accepted)");
    host.apply(&Op::Present);
    let seen = host.engine.slot_by_name("seen").and_then(Value::as_str);
    seen.expect("a text state").to_owned()
}

fn metrics(id: &str, view: &str) -> Host {
    open(&format!(
        "component App:\n  state seen = \"\"\n  action look:\n    \
         seen = (match scrollMetrics(\"{id}\") {{ case some(m) => `${{m.scrollLeft}},${{m.scrollTop}} \
         ${{m.scrollWidth}}x${{m.scrollHeight}} ${{m.clientWidth}}x${{m.clientHeight}}`, \
         case none => \"none\" }})\n  view:\n    column width=200:\n      \
         button \"Look\" testId=\"look\" press=look\n{view}"
    ))
}

fn scroll(host: &mut Host, offset: f64) {
    let event = Event::Scroll {
        node: host.node("s"),
        motion: ScrollMotion::Offset(offset),
        position: None,
    };
    assert_eq!(host.engine.post(event), Verdict::Queued);
    assert_eq!(host.engine.run(), Verdict::Accepted);
}

/// The report of a host's scroll view, whose range its bars extend.
fn scroll_within(host: &mut Host, offset: f64, maximum: f64) {
    let node = host.node("s");
    let value = format!("{offset}/{maximum}").into_bytes();
    let header = host.scene.header;
    let record = exact_scene::Observation {
        session: header.session,
        generation: header.generation,
        revision: header.revision,
        node,
        node_generation: host.scene.item(node).unwrap().node.generation,
        kind: exact_scene::Observed::Scroll as u32,
        phase: exact_scene::Phase::Changed as u32,
        value_count: value.len() as u32,
        ..Default::default()
    };
    let event = Event::Observed { record, value };
    assert_eq!(host.engine.post(event), Verdict::Queued);
    assert_eq!(host.engine.run(), Verdict::Accepted);
}

/// Report the insets of the first scroller, as a host does after it lays out.
fn cover(host: &mut Host, [top, bottom]: [f32; 2]) {
    let revision = host.scene.header.revision;
    let (owner, fields) = host.engine.next_scroll_geometry(&mut 0).unwrap();
    assert_eq!(fields, 1);
    let sample = ScrollMeasurement {
        adjusted: SafeAreaInsets {
            top,
            bottom,
            ..Default::default()
        },
        ..Default::default()
    };
    // Nothing on the screen changes with the insets alone.
    let told = host
        .engine
        .update_scroll_geometry(revision, owner, Some(sample));
    assert_eq!(told, Verdict::Idle);
    let mut cursor = 0;
    let known = host.engine.next_acknowledged_scroll_geometry(&mut cursor);
    assert_eq!(known, Some((owner, 1, Some(sample))));
    assert!(host.engine.next_scroll_geometry(&mut cursor).is_none());
}

#[test]
fn scroll_metrics_count_like_a_browser() {
    let tall = "      scroll id=\"s\" testId=\"s\" height=100 padding=5 border=\"2px solid black\":\n        \
                column height=300\n";
    let mut host = metrics("s", tall);
    assert_eq!(read(&mut host), "0,0 196x310 196x110");
    scroll(&mut host, 60.25);
    assert_eq!(read(&mut host), "0,60.25 196x310 196x110");
    // A device rounds the end of its travel to its own pixels.
    scroll(&mut host, 199.7);
    assert_eq!(read(&mut host), "0,200 196x310 196x110");

    let row = |kind: &str, style: &str| {
        format!(
            "      {kind} id=\"s\" testId=\"s\" height=50 {style}:\n        \
             column width=320 height=50 flex-shrink=0\n"
        )
    };
    let across = "overflow-x=\"auto\" overflow-y=\"hidden\"";
    let mut host = metrics("s", &row("scroll", across));
    scroll(&mut host, 20.);
    assert_eq!(read(&mut host), "20,0 320x50 200x50");
    // This one may move both ways, but it holds nothing below.
    let mut host = metrics("s", &row("scroll", "overflow=\"auto\""));
    scroll_within(&mut host, 20., 120.);
    assert_eq!(read(&mut host), "20,0 320x50 200x50");
    let rtl = "overflow-x=\"auto\" overflow-y=\"hidden\" direction=\"rtl\"";
    let mut host = metrics("s", &row("scroll", rtl));
    assert_eq!(read(&mut host), "0,0 320x50 200x50");
    // A host counts from the left edge, where this content ends.
    scroll(&mut host, 100.);
    assert_eq!(read(&mut host), "-20,0 320x50 200x50");
    scroll(&mut host, 0.);
    assert_eq!(read(&mut host), "-120,0 320x50 200x50");
    // No host scrolls this box, so it stays at its start.
    let mut host = metrics("s", &row("row", rtl));
    assert_eq!(read(&mut host), "0,0 320x50 200x50");
    // Nobody can scroll this box, but a browser still says how much it hides.
    let mut host = metrics("s", &row("row", "overflow=\"hidden\""));
    assert_eq!(read(&mut host), "0,0 320x50 200x50");
    let mut host = metrics("s", &row("row", ""));
    assert_eq!(read(&mut host), "none");
    let mut host = metrics("absent", tall);
    assert_eq!(read(&mut host), "none");
}

#[test]
fn bars_of_the_host_leave_less_room_and_add_no_content() {
    let scroller = |height: u32| {
        format!(
            "      scroll id=\"s\" testId=\"s\" height=100 padding=5:\n        \
             column height={height}\n"
        )
    };
    let mut host = metrics("s", &scroller(300));
    cover(&mut host, [30., 10.]);
    assert_eq!(read(&mut host), "0,0 200x310 200x70");
    // The host scrolls farther by what its bars cover.
    scroll_within(&mut host, 240., 240.);
    assert_eq!(read(&mut host), "0,240 200x310 200x70");
    cover(&mut host, [0., 0.]);
    assert_eq!(read(&mut host), "0,200 200x310 200x110");

    // This content fits the box, but not the part that the bars leave.
    let mut host = metrics("s", &scroller(70));
    assert_eq!(read(&mut host), "0,0 200x110 200x110");
    cover(&mut host, [30., 10.]);
    assert_eq!(read(&mut host), "0,0 200x80 200x70");
    let mut host = metrics("s", &scroller(20));
    cover(&mut host, [30., 10.]);
    assert_eq!(read(&mut host), "0,0 200x70 200x70");
}

#[test]
fn a_plain_list_reads_the_corrected_offset_after_layout() {
    let mut host = open(
        r#"component App:
  state grown = false
  state seen = ""
  action grow:
    grown = true
  action look:
    seen = (match scrollMetrics("s") { case some(m) => `${m.scrollTop}`, case none => "none" })
  view:
    column:
      button "Grow" testId="grow" press=grow
      button "Read" testId="look" press=look
      list id="s" testId="s" height=200 virtualized=false listStyle="none":
        column height=320
        if grown:
          column height=20
        column height=60
        column height=500
"#,
    );
    scroll_within(&mut host, 310., 680.);
    assert_eq!(read(&mut host), "310");
    assert_eq!(host.apply(&Op::Press("grow")), "(Queued, Accepted)");
    host.apply(&Op::Present);
    scroll_within(&mut host, 330., 700.);
    assert_eq!(read(&mut host), "330");
}

#[test]
fn a_virtual_list_answers_with_its_whole_height() {
    let list = "      list id=\"s\" testId=\"s\" height=100 virtualized=true estimated-item-height=20:\n        \
                for n in range(500) key=n:\n          column height=20\n";
    let mut host = metrics("s", list);
    assert_eq!(read(&mut host), "0,0 200x10000 200x100");
    scroll(&mut host, 4000.);
    host.apply(&Op::Present);
    assert_eq!(read(&mut host), "0,4000 200x10000 200x100");

    // Nothing listens to this list, and the host scrolls it farther by what its bars cover.
    let mut host = metrics("s", list);
    cover(&mut host, [30., 10.]);
    assert_eq!(read(&mut host), "0,0 200x10000 200x60");
    scroll_within(&mut host, 9940., 9940.);
    host.apply(&Op::Present);
    assert_eq!(read(&mut host), "0,9940 200x10000 200x60");
    // These rows fit the box, but not the part that the bars leave.
    let mut host = metrics("s", &list.replace("500", "4"));
    cover(&mut host, [30., 10.]);
    assert_eq!(read(&mut host), "0,0 200x80 200x60");
}

#[test]
fn a_range_is_read_from_the_field_that_shows_the_id() {
    use core::cell::RefCell;
    use exact_core_plan::RangeReader;
    use std::rc::Rc;
    let mut host = open(
        r#"component App:
  state seen = ""
  state start = 1
  state end = 3
  state name = "draft"
  action look:
    let r = rangeFrame(name, start, end)
    seen = `${r.x},${r.y} ${r.width}x${r.height} ${r.unavailable}`
  action far:
    end = 2.9
  action back:
    start = 4
  action below:
    start = -0.5
  action box:
    name = "box"
    start = 0
  view:
    column:
      input id="draft" testId="draft" value="a🌊z" aria-label="Draft"
      column id="box"
      button "Look" testId="look" press=look
      button "Far" testId="far" press=far
      button "Back" testId="back" press=back
      button "Below" testId="below" press=below
      button "Box" testId="box" press=box
"#,
    );
    // An app on a host that reads no field gets no guess.
    assert_eq!(read(&mut host), "0,0 0x0 true");
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    let reader: RangeReader = Rc::new(move |field, range| {
        log.borrow_mut().push((field, range));
        (range[1] < 9).then_some([4., 2., 12.5, 18.])
    });
    host.engine.read_ranges(reader);
    assert_eq!(read(&mut host), "4,2 12.5x18 false");
    let node = host.node("draft");
    let field = [node, host.scene.item(node).unwrap().node.generation];
    let press = |host: &mut Host, name: &'static str| {
        assert_eq!(host.apply(&Op::Press(name)), "(Queued, Accepted)");
        host.apply(&Op::Present);
        (read(host), core::mem::take(&mut *asked.borrow_mut()))
    };
    let answer = "4,2 12.5x18 false".to_owned();
    let none = || "0,0 0x0 true".to_owned();
    assert_eq!(
        press(&mut host, "far"),
        (answer, vec![(field, [1, 3]), (field, [1, 2])])
    );
    for wrong in ["back", "below", "box"] {
        assert_eq!(press(&mut host, wrong), (none(), vec![]), "{wrong}");
    }
}

//! The web page of an `iframe`: its presenter, its commands and its reports.
use super::*;

#[test]
fn iframe_boot_requires_the_presenter_and_load_tracks_the_published_source() {
    let plan = contract::compile(
        r#"component App:
  state count = 0
  action loaded:
    count = count + 1
    reload("tab")
  view:
    column:
      text count.toString()
      iframe id="tab" src="data:text/html,Hello" sandbox="allow-scripts" load=loaded height=200
"#,
    )
    .unwrap();
    let result = Session::boot(
        &plan.encode(),
        1,
        exact_engine_api::DEFAULT_VIEWPORT,
        Default::default(),
        crate::FixedMeasure,
    );
    #[cfg(not(all(exact_native, exact_android_frames)))]
    assert!(result
        .err()
        .expect("missing iframe presenter")
        .contains("exact_android_frames"));
    #[cfg(all(exact_native, exact_android_frames))]
    {
        let mut session = result.unwrap();
        let bytes = session.take_and_acknowledge_delta().unwrap();
        let offset = bytes.windows(4).position(|tag| tag == b"EXWF").unwrap();
        let id = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
        assert_eq!(
            &bytes[offset + 8..offset + 33],
            b"\x03\x14\0\0\0data:text/html,Hello"
        );
        let rev = session.snapshot().header.revision;
        let generation = session.snapshot().item(id).unwrap().node.generation;
        let load = exact_scene::NativeEvent::Load as u32;
        assert!(!session.native_event(rev, id, generation, load, "data:text/html,Old".into(), 1));
        assert!(session.take_delta().is_none());
        assert!(session.native_event(rev, id, generation, load, "data:text/html,Hello".into(), 2));
        let bytes = session.take_and_acknowledge_delta().unwrap();
        assert!(bytes
            .windows(8)
            .any(|w| &w[..4] == b"EXWR" && w[4..] == id.to_le_bytes()));
        assert!(session.take_delta().is_none());
        assert!(session
            .snapshot()
            .tables()
            .sides
            .texts
            .values()
            .any(|(_, text)| text == "1"));
    }
}

#[cfg(all(exact_native, exact_android_frames, exact_dialogs))]
#[test]
fn iframe_commands_and_reports_reach_a_page_behind_inert_content_and_a_dialog() {
    let plan = contract::compile(
        r#"component App:
  state seen = ""
  state zero = 0
  action changed(e: FrameNavigation):
    seen = e.url + " " + e.title + " " + (e.canGoBack ? "back" : "") + (e.canGoForward ? "ahead" : "") + (e.loading ? "loading" : "")
  action failed(e: FrameNavigation):
    seen = e.error + " " + e.message
  action go:
    navigate("tab", "https://example.com/é")
    traverseHistory("tab", -2)
    traverseHistory("tab", zero / zero)
    stopLoading("tab")
    showModal("ask")
  view:
    column:
      button "Go" press=go
      column inert=true:
        iframe id="tab" src="data:text/html,A\nB" height=200 currententrychange=changed navigateerror=failed
      text seen
      dialog id="ask":
        text "Allow?"
"#,
    )
    .unwrap();
    let mut session = open_with_kept(&Store::default(), &plan, None);
    let commands = |bytes: &[u8]| {
        let starts = bytes.windows(4).enumerate().filter(|(_, w)| w == b"EXWR");
        starts
            .map(|(at, _)| {
                let word =
                    |i: usize| i32::from_le_bytes(bytes[at + i..at + i + 4].try_into().unwrap());
                let url = &bytes[at + 17..at + 17 + word(13) as usize];
                let url = std::str::from_utf8(url).unwrap().to_owned();
                (word(4) as u32, bytes[at + 8], word(9), url)
            })
            .collect::<Vec<_>>()
    };
    press(&mut session, 1);
    let mut sent = commands(&session.take_and_acknowledge_delta().unwrap());
    while let Some(bytes) = session.take_and_acknowledge_delta() {
        sent.extend(commands(&bytes));
    }
    let frame = sent[0].0;
    assert_eq!(
        sent,
        [
            (frame, 1, 0, "https://example.com/é".to_owned()),
            (frame, 2, -2, String::new()),
            (frame, 2, 0, String::new()),
            (frame, 3, 0, String::new()),
        ]
    );
    let report = |session: &mut Session, value: &str| {
        let header = session.snapshot().header;
        let generation = session.snapshot().item(frame).unwrap().node.generation;
        let kind = exact_scene::NativeEvent::Navigate as u32;
        let ok = session.native_event(header.revision, frame, generation, kind, value.into(), 1);
        session.take_and_acknowledge_delta();
        ok
    };
    let shows = |session: &Session, seen: &str| {
        let texts = &session.snapshot().tables().sides.texts;
        assert!(texts.values().any(|(_, text)| text == seen), "{seen}");
    };
    let moved = "2\n5\nhttps://example.com/b\n\nTitle\n\n\ndata:text/html,A\nB";
    assert!(report(&mut session, moved));
    shows(&session, "https://example.com/b Title backloading");
    // Another source, an unread event, an unknown event and a short report.
    for refused in [
        "2\n0\nurl\n\n\n\n\ndata:text/html,Old",
        "3\n0\nurl\n\n\n\n\ndata:text/html,A\nB",
        "9\n0\nurl\n\n\n\n\ndata:text/html,A\nB",
        "2\n0\nurl",
    ] {
        report(&mut session, refused);
        shows(&session, "https://example.com/b Title backloading");
    }
    report(
        &mut session,
        "4\n0\nurl\n\n\nAbortError\nstopLoading\ndata:text/html,A\nB",
    );
    shows(&session, "AbortError stopLoading");
}

#[cfg(all(exact_native, exact_android_frames))]
#[test]
fn a_command_to_an_iframe_that_left_reaches_nobody() {
    let plan = contract::compile(
        r#"component App:
  state open = true
  action drop:
    open = false
    stopLoading("tab")
  view:
    column:
      button "Drop" press=drop
      if open:
        iframe id="tab" src="data:text/html,Hello" height=200
"#,
    )
    .unwrap();
    let mut session = open_with_kept(&Store::default(), &plan, None);
    press(&mut session, 1);
    while let Some(bytes) = session.take_and_acknowledge_delta() {
        assert!(!bytes.windows(4).any(|w| w == b"EXWR"));
    }
}

#[cfg(all(exact_native, exact_android_frames, exact_dialogs))]
#[test]
fn iframe_reload_waits_for_the_dialog_and_a_refused_turn_drops_it() {
    let plan = contract::compile(
        r#"component App:
  action refresh:
    reload("tab")
    showModal("notice")
  view:
    column:
      button "Refresh" press=refresh
      iframe id="tab" src="data:text/html,Hello" height=200
      dialog id="notice":
        text "Notice"
"#,
    )
    .unwrap();
    for refuse in [true, false] {
        let mut session = open_with_kept(&Store::default(), &plan, None);
        press(&mut session, 1);
        let reloads = |b: &[u8]| b.windows(4).filter(|&tag| tag == b"EXWR").count();
        assert_eq!(reloads(session.take_delta().unwrap()), 0);
        if refuse {
            assert!(session.rollback_failed_take());
        } else {
            assert!(session.acknowledge_in_flight());
        }
        assert_eq!(
            reloads(&session.take_and_acknowledge_delta().unwrap()),
            usize::from(!refuse)
        );
    }
}

#[cfg(all(not(exact_native), exact_android_frames, exact_field_commands))]
#[test]
fn iframe_reload_with_a_dynamic_non_frame_target_does_not_enter_the_field_tail() {
    let plan = contract::compile(
        r#"component App:
  state name = "tab"
  action go:
    reload(name)
  view:
    column id="tab":
      button "Refresh" press=go
"#,
    )
    .unwrap();
    let mut session = open_with_kept(&Store::default(), &plan, None);
    press(&mut session, 1);
    session.take_and_acknowledge_delta();
    assert!(session.take_delta().is_none());
}

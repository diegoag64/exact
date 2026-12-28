//! Which open popovers another one hides.

use super::dialog_tests::{boot_popovers, pump_all};

/// The rule of `showPopover()` and `showModal()` in HTML, which sends a hidden popover no `close`.
#[test]
fn opening_hides_the_popovers_that_it_does_not_come_from() {
    let source = r#"component App:
  state closed = 0
  action gone:
    closed = closed + 1
  view:
    main:
      for name in ["auto", "other", "hint", "tip", "manual", "ask"] key=name:
        button name popovertarget=name testId=`open-${name}`
      text `Closed ${closed}` testId="closed"
      dialog id="auto" popover="auto" closedby="none" close=gone aria-label="auto":
        button "In" popovertarget="inner" testId="open-inner"
        button "Next" popovertarget="next" testId="open-next"
        button "Ask" commandfor="ask" command="show-modal" testId="modal"
        column id="inner" popover="auto" aria-label="inner"
      column id="next" popover="auto" aria-label="next":
        button "Last" popovertarget="last" testId="open-last"
      column id="last" popover="AUTO" aria-label="last"
      dialog id="other" popover="" close=gone aria-label="other"
      column id="hint" popover="hint" aria-label="hint"
      column id="tip" popover="hint" aria-label="tip"
      column id="manual" popover="manual" aria-label="manual"
      dialog id="ask" aria-label="ask"
"#;
    for (presses, open) in [
        (&["open-auto", "open-other"][..], &["other"][..]),
        (&["open-other", "open-auto"], &["auto"]),
        (&["open-auto", "open-inner"], &["auto", "inner"]),
        (
            &["open-auto", "open-next", "open-last"],
            &["auto", "next", "last"],
        ),
        (
            &["open-auto", "open-next", "open-inner"],
            &["auto", "inner"],
        ),
        (
            &["open-auto", "open-next", "open-last", "open-other"],
            &["other"],
        ),
        (
            &["open-manual", "open-auto", "open-other"],
            &["manual", "other"],
        ),
        (&["open-auto", "open-manual"], &["auto", "manual"]),
        (&["open-auto", "open-hint", "open-tip"], &["auto", "tip"]),
        (&["open-hint", "open-auto"], &["auto"]),
        (&["open-manual", "open-auto", "modal"], &["manual", "ask"]),
    ] {
        let (mut session, mut scene) = boot_popovers(source);
        for (now, name) in presses.iter().enumerate() {
            let node = scene.any_by_test_id(name)[0];
            let generation = scene.nodes[&node].generation;
            assert!(session.press(scene.revision, node, generation, now as u64));
            pump_all(&mut session, &mut scene);
        }
        let tail = scene.dialogs.as_ref().unwrap();
        let title = |id| {
            let row = tail.dialogs.iter().find(|row| row.node == id).unwrap();
            row.title.as_str()
        };
        let shown: Vec<_> = tail.open_stack.iter().map(|&id| title(id)).collect();
        assert_eq!(shown, open, "{presses:?}");
        let count = scene.any_by_test_id("closed")[0];
        assert_eq!(scene.texts_under(count), ["Closed 0"], "{presses:?}");
    }
}

/// HTML gives each command to the presentation it belongs to, and sends `cancel` and `close` for a
/// modal dialog alone.
#[test]
fn a_command_closes_only_what_it_can_have_opened() {
    let source = r#"component App:
  state log = ""
  action note(what: string):
    log = `${log}${what};`
  action shut:
    close("d")
  view:
    main:
      button "Pop" popovertarget="d" popovertargetaction="show" testId="popover"
      button "Modal" commandfor="d" command="show-modal" testId="modal"
      text log testId="log"
      dialog id="d" popover="auto" cancel=note("cancel") close=note("close") aria-label="Panel":
        button "Close" commandfor="d" command="close" testId="close"
        button "Request" commandfor="d" command="request-close" testId="request-close"
        button "Script" press=shut testId="close()"
        button "Hide" commandfor="d" command="hide-popover" testId="hide-popover"
        button "Target" popovertarget="d" popovertargetaction="hide" testId="hide"
        button "Toggle" popovertarget="d" testId="toggle"
"#;
    for (opening, command, open, log) in [
        ("popover", "close", true, ""),
        ("popover", "request-close", true, ""),
        ("popover", "close()", true, ""),
        ("popover", "hide-popover", false, ""),
        ("popover", "hide", false, ""),
        ("popover", "toggle", false, ""),
        ("popover", "back", false, ""),
        ("modal", "close", false, "close;"),
        ("modal", "request-close", false, "cancel;close;"),
        ("modal", "close()", false, "close;"),
        ("modal", "hide-popover", true, ""),
        ("modal", "hide", true, ""),
        ("modal", "toggle", true, ""),
        ("modal", "back", false, "cancel;close;"),
    ] {
        let (mut session, mut scene) = boot_popovers(source);
        let mut revisions = 0;
        for (now, name) in (0..).zip([opening, command]) {
            if name == "back" {
                let row = &scene.dialogs.as_ref().unwrap().dialogs[0];
                session.dismiss_dialog(row.node, row.generation, true, now);
            } else {
                let node = scene.any_by_test_id(name)[0];
                let generation = scene.nodes[&node].generation;
                assert!(session.press(scene.revision, node, generation, now));
            }
            revisions = pump_all(&mut session, &mut scene).len();
        }
        if (opening, command) == ("popover", "close()") {
            assert_eq!(revisions, 0, "a command without effect publishes nothing");
        }
        let shown = !scene.dialogs.as_ref().unwrap().open_stack.is_empty();
        let heard = scene.texts_under(scene.any_by_test_id("log")[0]).concat();
        assert_eq!(
            (shown, heard.as_str()),
            (open, log),
            "{command} on a {opening}"
        );
    }
}

/// A native alert is not a popover, but the popover commands close it. A second press on its
/// toggle can arrive before the alert covers the page.
#[test]
fn a_popover_command_closes_a_native_alert() {
    let source = r#"component App:
  view:
    main:
      button "Toggle" popovertarget="d" testId="toggle"
      button "Hide" popovertarget="d" popovertargetaction="hide" testId="hide"
      column id="d" popover="auto" role="alertdialog" aria-label="Saved":
        text "The file is saved."
        button "OK" popovertarget="d" popovertargetaction="hide"
"#;
    for (presses, open) in [
        (&["toggle"][..], 1),
        (&["toggle", "toggle"], 0),
        (&["toggle", "hide"], 0),
    ] {
        let (mut session, mut scene) = boot_popovers(source);
        for (now, name) in (0..).zip(presses) {
            let node = scene.any_by_test_id(name)[0];
            let generation = scene.nodes[&node].generation;
            assert!(session.press(scene.revision, node, generation, now));
        }
        pump_all(&mut session, &mut scene);
        let tail = scene.dialogs.as_ref().unwrap();
        assert_ne!(tail.dialogs[0].kind, 3, "a native alert");
        assert_eq!(tail.open_stack.len(), open, "{presses:?}");
    }
}

use super::*;
use crate::failure_tests::grid_engine;
use crate::host_commands::TicketTarget;

#[test]
fn the_answer_to_a_reveal_runs_its_action_once() {
    use exact_scene::NativeEvent::RevealEnd;
    let plan = contract::compile(
        r#"component App
  state log = ""
  state last = 2
  action finished(ticket: number, outcome: string)
    log = `${log}${ticket} ${outcome}, `
  action reveal
    scrollIntoView("start", then=finished(last))
    scrollIntoView("start")
    scrollIntoView("nowhere", behavior="smooth", then=finished(9))
    last = 3
  task loaded mount
    after(10, reveal)
  view
    scroll height=180
      column id="start" height=600
"#,
    )
    .unwrap();
    let mut host = grid_engine(&plan, 7, 180.);
    host.open("/").unwrap();
    let h = host.take_revision().unwrap().unwrap().header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(host.acknowledge(ack), Verdict::Accepted);
    assert_eq!(host.clock_due(Some(10.)), Some(Verdict::Accepted));
    let commands = host.take_host_commands();
    use HostCommand::{Reveal, RevealTicket};
    use TicketTarget::{Missing, Shown};
    let [RevealTicket(first, Shown), Reveal(target, _), Reveal(..), RevealTicket(second, Missing)] =
        commands[..]
    else {
        panic!("wrong tickets: {commands:?}");
    };
    let mut answer = |ticket: u32, outcome: &str| {
        host.post(Event::Native {
            target: exact_scene::Target::new(h.revision, target, 1),
            kind: RevealEnd,
            request: ticket.into(),
            value: outcome.into(),
        });
        let verdict = host.run();
        let log = host.slot_by_name("log").unwrap();
        (verdict, log.as_str().unwrap().to_owned())
    };
    let log = |text: &str| text.to_owned();
    assert_eq!(
        answer(second, "removed"),
        (Verdict::Accepted, log("9 removed, "))
    );
    assert_eq!(answer(first, "done").0, Verdict::AppRefused);
    // The value is the one that the call was made with.
    let done = log("9 removed, 2 interrupted, ");
    assert_eq!(
        answer(first, "interrupted"),
        (Verdict::Accepted, done.clone())
    );
    assert_eq!(answer(first, "arrived"), (Verdict::Dropped, done));
}

#[test]
fn a_ticket_says_when_a_list_can_drop_the_target_on_the_way() {
    let plan = contract::compile(
        r#"component App
  state last = ""
  action finished(outcome: string)
    last = outcome
  action reveal
    scrollIntoView("rows", 100, behavior="smooth", then=finished)
    scrollIntoView("rows", 199, behavior="smooth", then=finished)
  task loaded mount
    after(10, reveal)
  view
    list id="rows" virtualized=true estimated-item-height=36 height=180
      for i in range(200) key=i
        text `Row ${i}` height=36
"#,
    )
    .unwrap();
    let mut host = grid_engine(&plan, 7, 180.);
    host.open("/").unwrap();
    for due in [Some(10.), None] {
        let h = host.take_revision().unwrap().unwrap().header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(host.acknowledge(ack), Verdict::Accepted);
        if due.is_some() {
            assert_eq!(host.clock_due(due), Some(Verdict::Accepted));
            continue;
        }
        let commands = host.take_acknowledged_host_commands(ack);
        // The list left the first row for the second one, so the host never sets off for it.
        use HostCommand::{Reveal, RevealTicket};
        use TicketTarget::{Missing, Shown};
        let [RevealTicket(first, Missing), RevealTicket(_, Shown), Reveal(row, _)] = commands[..]
        else {
            panic!("wrong tickets: {commands:?}");
        };
        host.post(Event::Native {
            target: exact_scene::Target::new(h.revision, row, 1),
            kind: exact_scene::NativeEvent::RevealEnd,
            request: first.into(),
            value: "removed".into(),
        });
        assert_eq!(host.run(), Verdict::Accepted);
        let last = host.slot_by_name("last").unwrap();
        assert_eq!(last.as_str(), Some("superseded"));
    }
}

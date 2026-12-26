//! Two readers of one question share its call, its values and its end.
use super::*;

const TWO_READERS: &str = r#"use observeDeck, Sample from "local/meter"
component App:
  state query = "red"
  state listed = true
  state counted = true
  resource page = observeDeck(deckID="birds", search=query) when listed as shape Sample else empty()
  resource total = observeDeck(deckID="birds", search="red") when counted as shape Sample else empty()
  action search(value: string):
    query = value
  action list(on: bool):
    listed = on
  action count(on: bool):
    counted = on
  action close:
    listed = false
    counted = false
  action again:
    refresh page
  view:
    column:
      text `${page.code} ${pending(page)} ${failed(page)} ${current(page)}` testId="page"
      text `${total.code} ${pending(total)} ${failed(total)} ${current(total)}` testId="total"
      button "Red" press=search("red") testId="red"
      button "Blue" press=search("blue") testId="blue"
      button "Open list" press=list(true) testId="open-list"
      button "Close list" press=list(false) testId="close-list"
      button "Open count" press=count(true) testId="open-count"
      button "Close count" press=count(false) testId="close-count"
      button "Close" press=close testId="close"
      button "Refresh" press=again testId="refresh"
"#;

/// What a provider sees: the calls that start and the tickets that end.
#[derive(Default)]
struct Provider {
    running: Vec<(String, Capability)>,
    starts: Vec<String>,
    ends: Vec<String>,
}

impl Provider {
    fn pump(&mut self, engine: &mut CoreEngine) {
        for call in engine.released_calls() {
            let Value::List(args) = Value::from_bytes(&call.args).unwrap() else {
                panic!("arguments form a list")
            };
            let Value::Record(fields) = &args[0] else {
                panic!("a stream takes one record")
            };
            let search = fields[1].as_str().unwrap().to_owned();
            self.starts.push(search.clone());
            self.running.push((search, call.capability));
        }
        let cancelled = engine.take_cancelled();
        self.running.retain(|(search, cap)| {
            let ended = cancelled.contains(&cap.ticket());
            assert_eq!(ended, !engine.accepts_reply(cap), "{search}");
            if ended {
                self.ends.push(search.clone());
            }
            !ended
        });
    }

    fn call(&self, search: &str) -> &Capability {
        let mut calls = self.running.iter().filter(|(s, _)| s == search);
        let (_, cap) = calls.next().expect("a running call");
        assert!(calls.next().is_none(), "one call for each question");
        cap
    }

    fn seen(&mut self) -> String {
        let mut seen: Vec<_> = self.starts.drain(..).map(|s| format!("+{s}")).collect();
        seen.extend(self.ends.drain(..).map(|s| format!("-{s}")));
        seen.join(" ")
    }
}

fn publish(engine: &mut CoreEngine, cap: &Capability, sequence: u64, code: &str) {
    assert_eq!(
        engine.publish_module_value(cap, sequence, sample(code)),
        Verdict::Accepted,
        "{code}"
    );
}

#[test]
fn two_readers_of_one_question_share_a_call_that_ends_with_the_last() {
    // Each path presses its buttons in order and names what the provider sees of each one.
    for path in [
        &[("blue", "+blue"), ("close-count", "-red")][..],
        &[("close-list", ""), ("close-count", "-red")],
        &[("close-count", ""), ("close-list", "-red")],
        &[("close", "-red")],
        &[("blue", "+blue"), ("red", "-blue"), ("close", "-red")],
        &[("close-count", ""), ("open-count", ""), ("close", "-red")],
        &[("close-list", ""), ("open-list", ""), ("close", "-red")],
    ] {
        let (_, mut engine, _) = boot_with_source(TWO_READERS);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red");
        let red = provider.call("red").clone();
        publish(&mut engine, &red, 1, "robin1");
        expect_text(&mut engine, "page", "robin1 false false true");
        expect_text(&mut engine, "total", "robin1 false false true");

        let (mut listed, mut counted, mut query) = (true, true, "red");
        let mut sequence = 1;
        for (button, seen) in path {
            press(&mut engine, button);
            provider.pump(&mut engine);
            assert_eq!(provider.seen(), *seen, "{path:?} {button}");
            match *button {
                "close" => (listed, counted) = (false, false),
                "close-list" => listed = false,
                "open-list" => listed = true,
                "close-count" => counted = false,
                "open-count" => counted = true,
                other => query = other,
            }
            // A reader that joins shows the latest value before the provider sends another.
            let expect = |engine: &mut CoreEngine, code: &str| {
                for (id, reads) in [("page", listed && query == "red"), ("total", counted)] {
                    if reads {
                        expect_text(engine, id, &format!("{code} false false true"));
                    }
                }
            };
            sequence += 1;
            if counted || listed && query == "red" {
                expect(&mut engine, &format!("robin{}", sequence - 1));
                publish(&mut engine, &red, sequence, &format!("robin{sequence}"));
                expect(&mut engine, &format!("robin{sequence}"));
            } else {
                let late = engine.publish_module_value(&red, sequence, sample("late"));
                assert_eq!(late, Verdict::Cancelled);
            }
            if *button == "blue" {
                publish(&mut engine, provider.call("blue"), 1, "jay");
                expect_text(&mut engine, "page", "jay false false true");
            }
        }
    }
}

#[test]
fn refreshing_one_reader_restarts_the_shared_call_for_both() {
    for refresher in ["list opened the call", "count opened the call"] {
        let (_, mut engine, _) = boot_with_source(TWO_READERS);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        let mut sequence = 1;
        if refresher.starts_with("count") {
            // The list leaves and comes back, so that the call is the count's.
            press(&mut engine, "close");
            press(&mut engine, "open-count");
            provider.pump(&mut engine);
            press(&mut engine, "open-list");
            provider.pump(&mut engine);
        }
        provider.seen();
        let first = provider.call("red").clone();
        publish(&mut engine, &first, sequence, "robin");
        press(&mut engine, "refresh");
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red -red", "{refresher}");
        let second = provider.call("red").clone();
        assert_ne!(first.ticket(), second.ticket());
        expect_text(&mut engine, "page", "robin true false false");
        expect_text(&mut engine, "total", "robin false false true");

        // The replaced call has no effect, also on a reader that keeps its first ticket.
        sequence += 1;
        assert_eq!(
            engine.publish_module_value(&first, sequence, sample("late")),
            Verdict::Cancelled
        );
        assert_eq!(engine.deliver(&first, unavailable()), Verdict::Cancelled);
        expect_text(&mut engine, "total", "robin false false true");
        publish(&mut engine, &second, 1, "kite");
        expect_text(&mut engine, "page", "kite false false true");
        expect_text(&mut engine, "total", "kite false false true");

        press(&mut engine, "close");
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "-red", "{refresher}");
    }
}

#[test]
fn a_shared_call_ends_for_every_reader_and_a_refresh_opens_the_next() {
    let end = Reply::Called(Ok(sample("robin").to_bytes()));
    for (reply, state) in [
        (unavailable(), "robin false true false"),
        (end, "robin false false true"),
    ] {
        let (_, mut engine, _) = boot_with_source(TWO_READERS);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        let first = provider.call("red").clone();
        publish(&mut engine, &first, 1, "robin");
        assert_eq!(engine.deliver(&first, reply), Verdict::Accepted);
        expect_text(&mut engine, "page", state);
        expect_text(&mut engine, "total", state);
        assert_eq!(engine.deliver(&first, unavailable()), Verdict::Consumed);
        provider.running.clear();
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red");

        press(&mut engine, "refresh");
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red");
        publish(&mut engine, provider.call("red"), 1, "kite");
        expect_text(&mut engine, "page", "kite false false true");
        expect_text(&mut engine, "total", state);
    }
}

#[test]
fn a_reader_that_cannot_take_a_value_fails_alone() {
    let (_, mut engine, _) = boot_with_source(
        r#"use observeDeck, searchCards, Sample from "local/meter"
component App:
  state counted = true
  resource page = observeDeck(deckID="birds", search="red") as shape Sample
  resource total = observeDeck(deckID="birds", search="red") when counted as shape Sample else empty()
  resource next = searchCards(deckID="birds", query="red", offset=1 / total.code.length) when current(total) as shape Sample else empty()
  action count(on: bool):
    counted = on
  view:
    column:
      text `${page.code} ${failed(page)}` testId="page"
      text `${total.code} ${failed(total)}` testId="total"
      button "Open count" press=count(true) testId="open-count"
      button "Close count" press=count(false) testId="close-count"
"#,
    );
    let red = engine.released_calls().remove(0).capability;
    publish(&mut engine, &red, 1, "robin");
    expect_text(&mut engine, "total", "robin false");
    // A question cannot ask for a number that is not finite.
    publish(&mut engine, &red, 2, "");
    expect_text(&mut engine, "page", " false");
    expect_text(&mut engine, "total", "robin true");
    publish(&mut engine, &red, 3, "kite");
    expect_text(&mut engine, "page", "kite false");
    expect_text(&mut engine, "total", "robin true");
    // It joins the running call again and takes a value that it accepts or refuses.
    for (sequence, code, total) in [(4, "", " true"), (5, "wren", "wren false")] {
        publish(&mut engine, &red, sequence, code);
        for id in ["close-count", "open-count"] {
            press(&mut engine, id);
            let calls = engine.released_calls();
            assert!(calls.iter().all(|call| call.source.contains("searchCards")));
        }
        expect_text(&mut engine, "page", &format!("{code} false"));
        expect_text(&mut engine, "total", total);
    }
}

#[test]
fn each_reader_of_a_bounded_stream_has_a_call_of_its_own() {
    let source = r#"use tally from "local/meter"
component App:
  resource first = tally(poll="lunch") as shape number else empty()
  resource second = tally(poll="lunch") as shape number else empty()
  view:
    text `${first} ${second}` testId="tally"
"#;
    let (_, mut engine, _) = boot_with_source(source);
    let calls = engine.released_calls();
    assert_eq!(calls.len(), 2);
    let opening = engine.publish_module_value(&calls[0].capability, 1, Value::Number(5.));
    assert_eq!(opening, Verdict::Accepted);
    expect_text(&mut engine, "tally", "5 0");
}

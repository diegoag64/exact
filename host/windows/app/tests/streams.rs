//! `event_streams` in the packaged page, from a server of the test (LLP 1016.000 D11).
#![cfg(feature = "streams")]
mod support;
use exact_windows_api::{describe, App};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    time::Duration,
};
use support::*;

const PAGE: &str = r#"type Edit = { text: string }
source edits() -> Edit:
  url "http://ADDRESS/edits"
  header "Authorization" "Bearer x"
component App:
  state live = true
  state log = ""
  resource event = edits() when live as shape Edit else empty()
  action opened:
    log = log + "open "
  action record:
    log = log + event.text + " "
  action toggle:
    live = !live
  view:
    column align-items="start":
      button "Toggle" press=toggle testId="toggle"
      text `log: ${log}`
"#;

fn accept(server: &TcpListener) -> TcpStream {
    let (socket, _) = server.accept().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let lines = BufReader::new(&socket).lines().map(Result::unwrap);
    let lines: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
    assert_eq!(lines[0], "GET /edits HTTP/1.1");
    let sent = |line: &str| lines.iter().any(|l| l.eq_ignore_ascii_case(line));
    assert!(sent("authorization: bearer x") && sent("accept: text/event-stream"));
    socket
}

#[test]
fn the_page_shows_each_event_and_closes_the_connection_with_its_gate() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let plan = contract::compile(&PAGE.replace("ADDRESS", &address)).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let app = App {
        streams: "event record opened - 60000 1 0".into(),
        ..describe(&root, false).unwrap()
    };
    let mut page = Page::open(|wake| begin(&root, app, plan, |_| (), wake));
    let mut socket = accept(&server);
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
    socket.write_all(head.as_bytes()).unwrap();
    page.says("log: open ");
    // The second event ends in another packet.
    let sent = b"data: {\"text\":\"one\"}\n\ndata: {\"text\":\"two\"}\n";
    socket.write_all(sent).unwrap();
    page.says("log: open one ");
    socket.write_all(b"\n").unwrap();
    page.says("log: open one two ");
    click(&mut page.display, "toggle");
    let end = socket.read(&mut [0]);
    assert!(end.map_or_else(|e| e.kind() == ErrorKind::ConnectionReset, |n| n == 0));
    click(&mut page.display, "toggle");
    accept(&server).write_all(head.as_bytes()).unwrap();
    page.says("log: open one two open ");
}

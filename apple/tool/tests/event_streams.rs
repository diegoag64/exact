//! The smallest iOS app that follows a declared event stream (LLP 1016.000 D9).
#![cfg(target_os = "macos")]

use exact_apple_tool::{build, simulator::Simulator};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

/// Without a button or a timer, an app takes the archive that otherwise only sends requests.
/// The event closes the gate, so a client that leaves has read it.
#[test]
#[ignore = "builds an iOS app and requires a simulator"]
fn an_app_with_a_stream_and_no_input_reads_its_events() -> exact_apple_tool::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.live","name":"Live"},
            "event_streams":{"event":{"on_event":"record","idle_ms":3600000}}}"#,
    )
    .unwrap();
    std::fs::write(
        &source,
        format!(
            r#"source events() -> string:
  url "http://{}/events"
component App:
  state live = true
  resource event = events() when live as shape string else empty()
  action record:
    live = event != "stop"
  view:
    text event
"#,
            listener.local_addr().unwrap()
        ),
    )
    .unwrap();
    let options = build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_core_from(options, "live", &source)?;
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
        }
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: \"go\"\n\n",
            )
            .unwrap();
        // The first event leaves the connection open.
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        assert!(stream.read(&mut [0]).is_err());
        stream.write_all(b"data: \"stop\"\n\n").unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    });
    let mut device = Simulator::fresh_named("event-streams")?;
    device.install(&product)?;
    let pid = device.start(&product, &[])?;
    server.join().unwrap();
    device.stop(pid)?;
    device.delete()
}

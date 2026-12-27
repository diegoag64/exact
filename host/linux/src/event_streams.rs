//! The connections of the streams that `event_streams` declares (LLP 1016.000 D11). The engine
//! decides when each one opens and ends. A thread waits for the server, and the host's own
//! thread runs every turn.
use crate::answer::{Mail, Mailbox};
use crate::{Calls, Host, Http};
use exact_core_engine::{StreamCommand, StreamInput};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{mpsc, Arc, Weak};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

/// The most that the engine reads in one turn of the host, so that a burst leaves room for input.
const PIECE: usize = 1024;

/// The declared streams of an app.
pub struct Declared {
    /// One row for each, as `CoreEngine::declare_event_streams` reads them.
    pub rows: String,
    /// End a socket call in which this thread waits, on a system where it outlasts the socket.
    pub interrupt: fn(&JoinHandle<()>),
}

/// What a connection reports.
pub(crate) enum Heard {
    Open(u16, String),
    Bytes(Vec<u8>),
    Closed,
    Idle,
    Failed(String),
}

pub(crate) struct Connections {
    started: Instant,
    interrupt: fn(&JoinHandle<()>),
    open: HashMap<u64, Connection>,
}

struct Connection {
    agent: ureq::Agent,
    thread: JoinHandle<()>,
    interrupt: fn(&JoinHandle<()>),
    /// Asks for the next piece. The thread ends once this is gone.
    next: mpsc::Sender<()>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.agent.clone().shutdown();
        (self.interrupt)(&self.thread);
    }
}

impl Connections {
    fn run(&mut self, command: StreamCommand, mailbox: &Arc<Mailbox>) {
        match command {
            StreamCommand::Start {
                id,
                url,
                headers,
                idle_ms,
                wait_ms,
            } => {
                let agent = crate::http_agent::streaming(Duration::from_millis(idle_ms.into()));
                let (next, asked) = mpsc::channel();
                let reader = Reader {
                    id,
                    url,
                    headers,
                    agent: agent.clone(),
                    asked,
                    mailbox: Arc::downgrade(mailbox),
                };
                let wait = Duration::from_millis(wait_ms.into());
                let thread = Builder::new().name("exact-stream".into());
                match thread.spawn(move || reader.run(wait)) {
                    Ok(thread) => {
                        let interrupt = self.interrupt;
                        let connection = Connection {
                            agent,
                            thread,
                            interrupt,
                            next,
                        };
                        self.open.insert(id, connection);
                    }
                    Err(e) => mailbox.put(Mail::Streamed(id, Heard::Failed(e.to_string()))),
                }
            }
            StreamCommand::Read(id) => {
                if let Some(connection) = self.open.get(&id) {
                    // A thread that has ended reported why.
                    let _ = connection.next.send(());
                }
            }
            StreamCommand::Stop(id) => drop(self.open.remove(&id)),
        }
    }
}

/// One connection, on its own thread.
struct Reader {
    id: u64,
    url: String,
    headers: Vec<(String, String)>,
    agent: ureq::Agent,
    asked: mpsc::Receiver<()>,
    mailbox: Weak<Mailbox>,
}

impl Reader {
    fn run(self, wait: Duration) {
        let stopped = self.asked.recv_timeout(wait) != Err(mpsc::RecvTimeoutError::Timeout);
        if let Some(end) = (!stopped).then(|| self.read()).flatten() {
            self.report(end);
        }
    }

    /// Nothing once the session is gone.
    fn report(&self, heard: Heard) -> Option<()> {
        self.mailbox.upgrade()?.put(Mail::Streamed(self.id, heard));
        Some(())
    }

    /// How the connection ended, or nothing when the engine stopped it.
    fn read(&self) -> Option<Heard> {
        if !exact_linux_api::read_url(&self.url) {
            let why = "A stream needs HTTPS or numeric loopback HTTP";
            return Some(Heard::Failed(why.into()));
        }
        let headers = self.headers.iter();
        let request = headers.fold(self.agent.get(&self.url), |request, (name, value)| {
            request.header(name, value)
        });
        let mut response = match request.call() {
            Ok(response) => response,
            Err(e) => return Some(ended(e)),
        };
        let types = response.headers().get_all("Content-Type").iter();
        let types: Vec<_> = types
            .map(|media| String::from_utf8_lossy(media.as_bytes()))
            .collect();
        let types = types.join(", ");
        self.report(Heard::Open(response.status().as_u16(), types))?;
        let mut body = response.body_mut().as_reader();
        let mut piece = [0; PIECE];
        loop {
            match body.read(&mut piece) {
                Ok(0) => return Some(Heard::Closed),
                Ok(n) => self.report(Heard::Bytes(piece[..n].into()))?,
                Err(e) => return Some(ended(e.into())),
            }
            self.asked.recv().ok()?;
        }
    }
}

fn ended(error: ureq::Error) -> Heard {
    match error {
        ureq::Error::Timeout(_) => Heard::Idle,
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => Heard::Idle,
        error => Heard::Failed(error.to_string()),
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Read the declared streams. Call before the first request of the session goes out.
    pub(crate) fn read_streams(&mut self, Declared { rows, interrupt }: Declared) {
        if rows.is_empty() {
            return;
        }
        self.engine.declare_event_streams(&rows);
        self.streams = Some(Box::new(Connections {
            started: Instant::now(),
            interrupt,
            open: HashMap::new(),
        }));
    }

    /// Do what the engine asks of the connections, and return whether it asked for anything.
    pub(crate) fn run_streams(&mut self) -> bool {
        let Some(streams) = &mut self.streams else {
            return false;
        };
        let commands = self.engine.take_stream_commands();
        let asked = !commands.is_empty();
        for command in commands {
            streams.run(command, &self.mailbox);
        }
        asked
    }

    pub(crate) fn hear_stream(&mut self, id: u64, heard: Heard) {
        let Some(streams) = &self.streams else { return };
        let now = streams.started.elapsed().as_secs_f64() * 1000.;
        let input = match &heard {
            Heard::Open(status, media) => StreamInput::Open(*status, media),
            Heard::Bytes(bytes) => StreamInput::Bytes(bytes),
            Heard::Closed => StreamInput::Closed,
            Heard::Idle => StreamInput::Idle,
            Heard::Failed(why) => StreamInput::Failed(why),
        };
        self.engine.stream_input(id, input, now);
    }
}

#[cfg(test)]
mod tests;

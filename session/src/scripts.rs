//! Runs `app.ts` without a network. A request goes to the session's thread, which decides its
//! reply. One thread runs every function, as on a device: a function that waits in `fetch`
//! keeps the calls after it waiting. The threads take turns, so a run never depends on timing.
use crate::carried::{Hostless, Issued, ModuleNotice, ModuleWorker};
use crate::state::{Seen, State};
use crate::test_faults::{Faults, KeptSecrets};
use exact_engine_api::{Kind, Reply, Ticket, Work};
use exact_engine_carrier::{Answered, Asked, Heard};
use exact_js_ibex::capsec_carriers::{CarrierError, HttpRequest, HttpResponse, HttpTransport};
use exact_js_ibex::carrier::{HostlessCarrier, LocalRequest};
use exact_js_ibex::upload;
use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::Arc;

pub(crate) type Local =
    Box<dyn Fn(LocalRequest) -> Result<Vec<u8>, exact_engine_api::CallFailure> + Send>;

struct Command {
    target: (String, Kind),
    source: String,
    args: Vec<u8>,
}

/// What the script did last.
enum Step {
    /// It waits in `fetch` until the reply is sent, or fails when the sender is dropped.
    Requested(HttpRequest, SyncSender<Reply>),
    /// It tried to send an app file, and its `fetch` fails.
    Uploaded,
    Replied(Reply),
}

struct Transport(Sender<Step>);

impl HttpTransport for Transport {
    /// The grant check needs an address. A name that is not this machine's gets a public one.
    fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        let literal = host.trim_start_matches('[').trim_end_matches(']');
        Ok(match literal.parse() {
            Ok(ip) => vec![ip],
            Err(_) if host == "localhost" || host.ends_with(".localhost") => {
                vec![Ipv6Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into()]
            }
            Err(_) => vec![Ipv4Addr::new(93, 184, 216, 34).into()],
        })
    }

    fn file_bodies(&self) -> Result<upload::Read, &'static str> {
        Ok(upload::read)
    }

    fn open_file(&self, _: &str) -> Result<std::fs::File, String> {
        let _ = self.0.send(Step::Uploaded);
        Err("`exact test` has no app files to send. Test the rest of the function here, and the upload on iOS or macOS".into())
    }

    fn send_hop(
        &self,
        request: &HttpRequest,
        _: IpAddr,
        _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        let (reply, answer) = sync_channel(1);
        let _ = self.0.send(Step::Requested(request.clone(), reply));
        match answer.recv() {
            Ok(Reply::Response {
                status,
                headers,
                body,
            }) => Ok(HttpResponse {
                status,
                headers,
                body: Box::new(std::io::Cursor::new(body)),
            }),
            Ok(Reply::Failed { message, .. }) => Err(CarrierError::Transport(message)),
            Ok(_) => unreachable!("a request gets a response or a failure"),
            Err(_) => Err(CarrierError::Transport("the request was cancelled".into())),
        }
    }
}

pub(crate) struct Script {
    steps: Receiver<Step>,
    commands: Sender<Command>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Script {
    pub fn start(
        plan: Vec<u8>,
        bytecode: Vec<u8>,
        local: Option<Local>,
        secrets: KeptSecrets,
    ) -> Result<Self, String> {
        let (commands, received) = channel::<Command>();
        let (step, steps) = channel();
        let (opened, open) = sync_channel(1);
        let run = move || {
            let http = Arc::new(Transport(step.clone()));
            let local = local.map(|answer| answer as _);
            let secrets = Some(Arc::new(secrets) as _);
            let carrier = HostlessCarrier::open(&plan, bytecode, http, local, secrets);
            let mut carrier = match carrier {
                Ok(carrier) => carrier,
                Err(why) => return drop(opened.send(Err(why))),
            };
            let _ = opened.send(Ok(()));
            for Command {
                target: (target, kind),
                source,
                args,
            } in received
            {
                let reply = carrier.reply((&target, kind), &source, &args);
                let _ = step.send(Step::Replied(reply));
            }
        };
        let thread = std::thread::Builder::new()
            .name("exact-test-ibex".into())
            .spawn(run)
            .map_err(|why| format!("start app.ts: {why}"))?;
        open.recv()
            .map_err(|_| "app.ts stopped as it started".to_string())??;
        Ok(Self {
            steps,
            commands,
            thread: Some(thread),
        })
    }

    fn call(&self, issued: &Issued, source: String, args: Vec<u8>) {
        let target = (issued.target.clone(), issued.capability.kind());
        let _ = self.commands.send(Command {
            target,
            source,
            args,
        });
    }

    fn next(&self) -> Step {
        let stopped = |_| Step::Replied(crate::carried::failed("app.ts", "its thread stopped"));
        self.steps.recv().unwrap_or_else(stopped)
    }

    /// Fail every request until the function ends. Its result has no caller.
    fn abandon(&self) {
        while !matches!(self.next(), Step::Replied(_)) {}
    }

    /// The verifier's walk withholds the reply to a request, as it does for a Contract source.
    pub fn withholding(self) -> ModuleWorker {
        Box::new(move |issued, source, args| {
            self.call(&issued, source, args);
            match self.next() {
                Step::Replied(reply) => Some(reply),
                Step::Requested(_, reply) => {
                    drop(reply);
                    self.abandon();
                    None
                }
                Step::Uploaded => {
                    self.abandon();
                    None
                }
            }
        })
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        // A function that waits for the session fails once these are gone, and the thread ends.
        (self.steps, self.commands) = (channel().1, channel().0);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Call {
    key: u64,
    issued: Issued,
}

impl Call {
    fn ticket(&self) -> Ticket {
        self.issued.capability.ticket
    }

    fn work(&self, request: HttpRequest) -> Seen {
        Work {
            capability: self.issued.capability.clone(),
            target: self.issued.target.clone(),
            method: request.method.as_str().into(),
            url: request.url,
            headers: request.headers,
            body: request.body,
            forced: false,
            cacheable: false,
        }
    }
}

/// What the session decides for a script.
pub(crate) trait Door {
    fn live(&self, ticket: Ticket) -> bool;
    /// The reply to a request, or `None` while the test holds it.
    fn request(&mut self, work: Seen, id: u64, faults: &Faults) -> Option<Reply>;
}

/// Run the calls the engine released, and deliver the replies the test released, in order.
/// Whether a reply was delivered.
pub(crate) fn run<E: crate::Carries + crate::Resolved + crate::Provenance>(
    state: &mut State<E>,
    carried: &mut Option<Hostless>,
    faults: &Faults,
) -> bool {
    let mut scripts = carried.as_mut().and_then(Hostless::scripts);
    let mut moved = false;
    loop {
        if let Some(scripts) = &mut scripts {
            scripts.advance(state, faults);
        }
        let Some(ready) = state.next_released() else {
            break;
        };
        moved = true;
        match (ready.request, &mut scripts) {
            (Some(id), Some(scripts)) => scripts.answer(id, ready.reply, state, faults),
            _ => state.land_released(ready, faults),
        }
    }
    if let Some(scripts) = scripts {
        let parked = scripts.parked.as_ref().map(|(_, id, _)| *id);
        state.wait_for_scripts(scripts.unanswered().collect(), |id| parked == Some(id));
        let cancelled = std::mem::take(&mut scripts.cancelled);
        if let Some(carried) = carried {
            for key in cancelled {
                carried.cancel(key);
            }
        }
    }
    moved
}

/// The calls of one authored test. Its steps answer the requests, and can hold the replies.
pub(crate) struct Scripts {
    /// The function that waits in `fetch`, and the number of its request. Dropped before
    /// `script`, whose thread would wait for it.
    parked: Option<(Call, u64, SyncSender<Reply>)>,
    queue: VecDeque<(Call, String, Vec<u8>)>,
    /// The keys of calls that ended without an answer.
    cancelled: Vec<u64>,
    requests: u64,
    script: Script,
    hear: ModuleNotice,
}

impl Scripts {
    pub fn new(script: Script, hear: ModuleNotice) -> Self {
        Self {
            parked: None,
            queue: VecDeque::new(),
            cancelled: Vec::new(),
            requests: 0,
            script,
            hear,
        }
    }

    pub fn ask(&mut self, issued: Issued, Asked { key, source, args }: Asked) {
        self.queue.push_back((Call { key, issued }, source, args));
    }

    /// Run calls in order until one waits for a reply that the test holds.
    fn advance(&mut self, door: &mut dyn Door, faults: &Faults) {
        if let Some((call, _, reply)) = self.parked.take_if(|(call, ..)| !door.live(call.ticket()))
        {
            drop(reply);
            self.script.abandon();
            self.cancelled.push(call.key);
        }
        self.queue.retain(|(call, ..)| {
            let live = door.live(call.ticket());
            if !live {
                self.cancelled.push(call.key);
            }
            live
        });
        while self.parked.is_none() {
            let Some((call, source, args)) = self.queue.pop_front() else {
                break;
            };
            self.script.call(&call.issued, source, args);
            self.follow(call, door, faults);
        }
    }

    fn answer(&mut self, request: u64, reply: Reply, door: &mut dyn Door, faults: &Faults) {
        if let Some((call, _, waiting)) = self.parked.take_if(|(_, id, _)| *id == request) {
            let _ = waiting.send(reply);
            self.follow(call, door, faults);
        }
    }

    fn follow(&mut self, call: Call, door: &mut dyn Door, faults: &Faults) {
        loop {
            match self.script.next() {
                Step::Requested(request, waiting) => {
                    self.requests += 1;
                    match door.request(call.work(request), self.requests, faults) {
                        Some(reply) => drop(waiting.send(reply)),
                        None => {
                            self.parked = Some((call, self.requests, waiting));
                            return;
                        }
                    }
                }
                Step::Uploaded => {}
                Step::Replied(reply) => {
                    if let Reply::Called(result) = &reply {
                        faults.lock().called(call.issued.target, result);
                    }
                    let key = call.key;
                    return (self.hear)(Heard::Answered(Answered { key, reply }));
                }
            }
        }
    }

    fn unanswered(&self) -> impl Iterator<Item = Ticket> + '_ {
        let parked = self.parked.iter().map(|(call, ..)| call);
        let queued = self.queue.iter().map(|(call, ..)| call);
        parked.chain(queued).map(Call::ticket)
    }
}

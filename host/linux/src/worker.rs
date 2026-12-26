//! One application interpreter per window, off the engine and UI threads.
use crate::{Answer, Calls};
use exact_engine_api::Reply;
use exact_js_ibex::{capsec_carriers::HttpCalls, IbexAppCarrier};
use exact_plan::{Plan, Value};
use std::{
    sync::{
        mpsc::{self, SyncSender},
        Arc,
    },
    thread,
    time::Duration,
};

pub(crate) const QUEUE_CAPACITY: usize = 128;

/// What only the window holds: the calls that it waits for. When it is gone the worker stops, and
/// so does a request that one of them sent.
pub(crate) type Owner = HttpCalls<()>;

pub(crate) struct Request {
    pub(crate) source: String,
    pub(crate) args: Vec<u8>,
    pub(crate) answer: Answer,
}

impl Request {
    pub(crate) fn invoke(self, app: &mut IbexAppCarrier) {
        let target = (self.answer.target.as_ref()).map(|(name, kind)| (name.as_str(), *kind));
        if let Reply::Called(reply) = app.reply(target, &self.source, &self.args) {
            self.answer.complete(reply);
        }
    }
}

pub(crate) type Store = Box<dyn FnMut(&str, &[u8]) -> exact_engine_api::Reply + Send>;

/// A window's bounded call queue. Only durable providers drain it on close. With `HTTP`, a function
/// can send requests, and the program links a client for them.
pub struct Worker<const DURABLE: bool, const HTTP: bool = false> {
    pub(crate) send: Option<SyncSender<Request>>,
    pub(crate) thread: Option<thread::JoinHandle<()>>,
    pub(crate) owner: Arc<Owner>,
}

// Only a durable worker keeps a JoinHandle. The detached variant owns
// just a sender and a lifetime token, never the interpreter or its result.
impl<const HTTP: bool> std::panic::UnwindSafe for Worker<false, HTTP> {}

#[cfg(feature = "app-http")]
impl Worker<false, true> {
    /// As [`Worker::verified`], for an app.ts that can send requests.
    pub fn sending(plan: &Plan, module: Vec<u8>) -> Result<Self, String> {
        IbexAppCarrier::verify_sending(plan, &module, &[])?;
        Self::open(plan.clone(), module, None)
    }
}

impl Worker<false> {
    /// Check the packaged exports before the first call. The embedding must
    /// route any names in `native` to its own bindings.
    pub fn verified(plan: &Plan, module: Vec<u8>, native: &[String]) -> Result<Self, String> {
        IbexAppCarrier::verify_partition(plan, &module, native)?;
        Self::open(plan.clone(), module, None)
    }

    /// Run the declared native functions on the same serial worker as app.ts.
    pub fn with_native(
        plan: &Plan,
        module: Vec<u8>,
        native: Vec<String>,
        mut call: impl FnMut(&str, &[Value]) -> Result<Value, String> + Send + 'static,
    ) -> Result<Self, String> {
        use exact_engine_api::{CallFailure, CallFailureKind};
        IbexAppCarrier::verify_partition(plan, &module, &native)?;
        let invoke = move |name: &str, args: &[u8]| {
            let result = match Value::from_bytes(args) {
                Ok(Value::List(items)) => call(name, items.as_ref()),
                _ => Err("Expected a native argument list".into()),
            };
            Reply::Called(
                result
                    .map(|value| value.to_bytes())
                    .map_err(|message| CallFailure::new(CallFailureKind::Unavailable, message)),
            )
        };
        Self::open(plan.clone(), module, Some((native, Box::new(invoke))))
    }
}

impl<const DURABLE: bool, const HTTP: bool> Worker<DURABLE, HTTP> {
    pub(crate) fn open(
        plan: Plan,
        module: Vec<u8>,
        mut native: Option<(Vec<String>, Store)>,
    ) -> Result<Self, String> {
        let (send, recv) = mpsc::sync_channel::<Request>(QUEUE_CAPACITY);
        let (ready, started) = mpsc::sync_channel(1);
        let owner = Arc::new(Owner::default());
        let window = Arc::downgrade(&owner);
        let thread = std::thread::Builder::new()
            .name("exact-app".into())
            .spawn(move || {
                let opened = IbexAppCarrier::from_plan(plan, module, Default::default());
                #[cfg(feature = "app-http")]
                let opened = opened.and_then(|app| match HTTP {
                    true => {
                        app.with_http_transport(Arc::new(crate::app_http::Sender(window.clone())))
                    }
                    false => Ok(app),
                });
                let _ = ready.send(opened.as_ref().map(|_| ()).map_err(Clone::clone));
                let Ok(mut app) = opened else { return };
                while let Some(request) =
                    crate::idle::after_turn(&recv, Duration::from_secs(1), || {
                        app.release_idle_vm();
                    })
                {
                    if !DURABLE && window.upgrade().is_none() {
                        break;
                    }
                    if let Some((_, store)) = native
                        .as_mut()
                        .filter(|(sources, _)| sources.contains(&request.source))
                    {
                        match store(&request.source, &request.args) {
                            exact_engine_api::Reply::Called(result) => {
                                request.answer.complete(result)
                            }
                            _ => request
                                .answer
                                .give(Err("Unexpected native document reply".into())),
                        }
                    } else {
                        let key = request.answer.key();
                        if HTTP {
                            HttpCalls::enter(&window, key);
                        }
                        request.invoke(&mut app);
                        if let Some(calls) = window.upgrade().filter(|_| HTTP) {
                            calls.finish(std::iter::once(key));
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        started
            .recv()
            .map_err(|_| "The app.ts worker stopped before startup")??;
        Ok(Self {
            send: Some(send),
            thread: DURABLE.then_some(thread),
            owner,
        })
    }
}

impl<const DURABLE: bool, const HTTP: bool> Drop for Worker<DURABLE, HTTP> {
    fn drop(&mut self) {
        self.send.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl<const DURABLE: bool, const HTTP: bool> Calls for Worker<DURABLE, HTTP> {
    fn durable() -> bool {
        DURABLE
    }

    fn cancellable() -> bool {
        HTTP
    }

    fn cancel(&mut self, key: u64) {
        if HTTP {
            self.owner.finish(std::iter::once(key));
        }
    }

    fn call(&mut self, source: &str, arguments: &[Value], answer: Answer) {
        let mut writer = exact_plan::bytes::Writer::default();
        Value::List(arguments.to_vec().into()).encode(&mut writer);
        self.enqueue(Request {
            source: source.into(),
            args: writer.into_vec(),
            answer,
        });
    }
}

impl<const DURABLE: bool, const HTTP: bool> Worker<DURABLE, HTTP> {
    pub(crate) fn enqueue(&self, request: Request) {
        let queue = self.send.as_ref().unwrap();
        if HTTP {
            self.owner.issue(request.answer.key(), ());
        }
        let failed = match queue.try_send(request) {
            Ok(()) => return,
            // Backpressure belongs on the engine thread. A burst of typing
            // must not evict the most recent checkpoint.
            Err(mpsc::TrySendError::Full(request)) if DURABLE => match queue.send(request) {
                Ok(()) => return,
                Err(error) => error.0,
            },
            Err(mpsc::TrySendError::Full(request) | mpsc::TrySendError::Disconnected(request)) => {
                request
            }
        };
        if HTTP {
            self.owner.finish(std::iter::once(failed.answer.key()));
        }
        failed
            .answer
            .give(Err("The application worker is busy or unavailable".into()));
    }
}

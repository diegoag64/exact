use super::*;
use crate::providers::{CallContext, Services, SessionGrants, Target};
use exact_module_door::CallOrigin;
use exact_module_schema::local::{self, rust::desktop};
use exact_module_schema::StreamContract;
use exact_plan::{Plan, Value};
use std::{
    env::consts,
    fs,
    sync::{atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

#[path = "../../../../../modules/rust-runtime/json.rs"]
mod json;
#[path = "../../../../../modules/rust-runtime/library.rs"]
mod library;
#[allow(dead_code)]
#[path = "../../../../../modules/rust-runtime/module.rs"]
mod module;

const BUILD: u64 = 7;
const LIMIT: Duration = Duration::from_secs(5);

/// An app's provider. It leaves a file in the folder of its first call when it is closed.
#[derive(Default)]
struct Provider(PathBuf);

impl module::Service for Provider {
    fn invoke(
        &mut self,
        context: &module::Context,
        operation: &str,
        fields: &module::Fields,
    ) -> Result<module::Json, String> {
        match operation {
            "echo" => Ok(vec![Some(fields["value"].clone()), None].into()),
            "cancelled" => {
                self.0 = context.data_dir()?.into();
                // The host cancels while the provider runs.
                fs::write(self.0.join("runs"), "").map_err(|e| e.to_string())?;
                Ok(until(|| context.cancelled()).into())
            }
            _ => panic!("the module's own fault"),
        }
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        let _ = fs::write(self.0.join("closed"), "");
        panic!("a second fault");
    }
}

/// Whether `event` came in time.
fn until(mut event: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + LIMIT;
    while !event() && Instant::now() < end {
        std::thread::yield_now();
    }
    event()
}

fn context(folder: Option<&Path>) -> Context {
    Context {
        call: CallContext {
            session_id: 1,
            generation: 1,
            owner: 1,
            request_id: 1,
            origin: CallOrigin::App,
            user_activation: false,
            foreground: false,
            parent_lease: None,
            presentation_id: None,
        },
        data_dir: folder.map(Arc::from),
        cancelled: Arc::default(),
        output: None,
    }
}

#[test]
fn a_library_answers_until_it_panics_and_is_closed() {
    let folder = tempfile::tempdir().unwrap();
    let interface = library::interface::<Provider>(BUILD);
    let interface: &Interface = Box::leak(Box::new(interface));
    let mut module = unsafe { Module::open(interface, BUILD) }.unwrap();
    let fields = Fields::from([("value".into(), "a \"b\"\n\u{1f600}".into())]);
    let mut call = |context: &Context, name: &str| module.call(context, name, &fields, None);

    let answer = call(&context(None), "echo").unwrap();
    assert_eq!(answer, serde_json::json!(["a \"b\"\n\u{1f600}", null]));
    let error = call(&context(None), "cancelled").unwrap_err();
    assert!(error.contains("no folder"), "{error}");

    let running = context(Some(folder.path()));
    let cancelled = running.cancelled.clone();
    let runs = folder.path().join("runs");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            assert!(until(|| runs.exists()));
            cancelled.store(true, Ordering::Release);
        });
        assert_eq!(call(&running, "cancelled"), Ok(true.into()));
    });

    assert_eq!(
        call(&context(None), "none").unwrap_err(),
        "provider panicked"
    );
    assert_eq!(
        call(&context(None), "echo").unwrap_err(),
        "provider retired"
    );
    assert!(!folder.path().join("closed").exists());
    drop(module);
    assert!(folder.path().join("closed").exists());
}

#[test]
fn a_library_of_another_build_is_refused() {
    let interface = library::interface::<Provider>(BUILD);
    assert!(unsafe { Module::open(&interface, BUILD + 1) }.is_none());
    let other = Interface {
        version: VERSION + 1,
        ..interface
    };
    assert!(unsafe { Module::open(&other, BUILD) }.is_none());
    assert!(unsafe { Module::open(std::ptr::null(), BUILD) }.is_none());
}

const PROVIDER: &str = "use super::api::{Context, Operations, ReadArgs};

#[derive(Default)]
pub struct Provider(u32);

impl Operations for Provider {
    fn read(&mut self, context: &Context, args: ReadArgs) -> Result<String, String> {
        self.0 += 1;
        let folder = context.data_dir()?.display();
        Ok(format!(\"{} {} {folder}\", catalog::title(&args.name), self.0))
    }
}
";

/// The module of an app with a crate of its own. The lock names no download.
const APP: [(&str, &str); 8] = [
    (
        "app.json",
        r#"{"app":{"id":"org.example.meter","name":"Meter"},"packages":["local/meter-log"]}"#,
    ),
    (
        "app.contract",
        r#"use read from "local/meter-log"
component App:
  mutation answer as shape string then show
  state text = ""
  action start:
    send answer = read(name="shelf")
  action show:
    match answer:
      some(value):
        text = value
      none:
        text = ""
  view:
    column:
      button "Read" press=start testId="start"
      text text testId="text"
"#,
    ),
    (
        "modules/meter-log/module.contract",
        "module:\n  async read(name: string) -> string\n",
    ),
    ("modules/meter-log/rust/lib.rs", PROVIDER),
    (
        "modules/meter-log/rust/Cargo.toml",
        "[package]\nname = \"meter\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ncatalog = { path = \"../../../crates/catalog\" }\n",
    ),
    (
        "modules/meter-log/rust/Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"catalog\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"meter\"\nversion = \"0.1.0\"\ndependencies = [\n \"catalog\",\n]\n",
    ),
    (
        "crates/catalog/Cargo.toml",
        "[package]\nname = \"catalog\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    ),
    (
        "crates/catalog/src/lib.rs",
        "pub fn title(name: &str) -> String {\n    name.to_uppercase()\n}\n",
    ),
];

#[test]
fn a_panic_in_the_program_does_not_reach_the_library() {
    let latest = StreamContract::LatestValue { window_ms: 16 };
    let (output, line, mailbox) = super::super::stream::tests::output(latest);
    let session = output.session.clone();
    let lent = stream(Arc::new(output));
    mailbox.wake_with(Box::new(|| panic!("a wake of the program")));
    assert!(!unsafe { (lent.send)(lent.owner, Text::new("1")) });
    assert_eq!(mailbox.take(true).len(), 1);

    let thread = std::thread::spawn(move || {
        let _held = session.lock().unwrap();
        panic!("a thread of the program");
    });
    assert!(thread.join().is_err());
    unsafe { (lent.release)(lent.owner) };
    assert_eq!(Arc::strong_count(&line), 1);
}

fn write(app: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = app.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// This computer, as Rust names it.
fn triple() -> String {
    let system = match consts::OS {
        "macos" => "apple-darwin",
        "windows" => "pc-windows-msvc",
        _ => "unknown-linux-gnu",
    };
    format!("{}-{system}", consts::ARCH)
}

#[test]
#[ignore = "hourly: builds a module's library with Cargo"]
fn a_rust_provider_answers_from_its_own_library() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    write(app, &APP);
    let (host, extension) = match consts::OS {
        "windows" => (Target::Windows, "dll"),
        _ => (Target::Linux, "so"),
    };
    let schema = local::load(app, "local/meter-log", host).unwrap();
    let library = desktop::Library::select(&schema, host, "digest");
    let library = library.unwrap().unwrap();
    let build = || library.build(app, &app.join("target"), &triple(), app);
    build().unwrap();

    let path = app.join(library.file());
    assert!(path.ends_with(format!("exact_module_meter_log.{extension}")));
    let refusal = |path: &Path, build| {
        let mut service = Library::new(path.into(), build, None);
        service.invoke(&context(None), "read", &Fields::new())
    };
    let error = refusal(&path, library.build + 1).unwrap_err();
    assert!(error.contains("another build of the app"), "{error}");
    let error = refusal(&app.join("missing.so"), library.build).unwrap_err();
    assert!(error.contains("missing.so did not load. "), "{error}");

    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let plan = Plan::decode(&plan.encode()).unwrap();
    let schema = serde_json::to_vec(&schema).unwrap();
    let number = library.build;
    let package = Package::linked(&schema, move || Box::new(Library::new(path, number, None)));
    let packages = vec![package.unwrap()];
    let grants = SessionGrants::default();
    let calls = Services::start(&plan, packages, grants, Some(app), host);
    let mut host = crate::Host::boot(plan, "/", calls.unwrap(), (), (480, 360)).unwrap();
    let (wake, ready) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    for count in 1..3 {
        host.frame().unwrap();
        host.press(host.find("start").unwrap()).unwrap();
        ready.recv_timeout(LIMIT).unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        let expected = format!(
            "SHELF {count} {}",
            app.join("modules").join("meter-log").display()
        );
        assert_eq!(host.text("text"), Some(expected));
    }

    // Without this refusal, the first call would find that a function is missing.
    let missing = "unsafe extern \"C\" {\n    fn nowhere();\n}\n\npub fn title(_: &str) -> String {\n    unsafe { nowhere() };\n    String::new()\n}\n";
    fs::write(app.join("crates/catalog/src/lib.rs"), missing).unwrap();
    assert!(build().unwrap_err().contains("did not build"));
}

const STREAMS: &str = r#"use super::api::{BeatsArgs, Context, NewestArgs, Operations, OwnerArgs, Sender, SentArgs};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, Ordering::SeqCst},
        mpsc::channel,
        Arc,
    },
    thread,
};

#[derive(Default)]
pub struct Provider {
    sent: Arc<AtomicU32>,
    kept: Option<Sender<f64>>,
}

struct Leaves(PathBuf);

impl Drop for Leaves {
    fn drop(&mut self) {
        fs::write(&self.0, "").unwrap();
    }
}

impl Operations for Provider {
    fn beats(&mut self, context: &Context, args: BeatsArgs, sender: Sender<f64>) -> Result<(), String> {
        let folder = context.data_dir()?.to_owned();
        let sent = self.sent.clone();
        let (tell, told) = channel();
        let unheard = Leaves(folder.join("unheard"));
        sender.on_close(|| panic!("a hook of the provider"));
        sender.on_close(move || {
            tell.send("closed").unwrap();
            drop(unheard);
        });
        thread::spawn(move || {
            for value in 1..=args.count as u32 {
                if sender.send(value.into()).is_err() {
                    let told = told.recv().unwrap();
                    sender.on_close(move || fs::write(folder.join(told), "").unwrap());
                    return assert!(sender.closed());
                }
                sent.fetch_add(1, SeqCst);
            }
            panic!("a thread of the provider");
        });
        Ok(())
    }

    fn newest(&mut self, _: &Context, args: NewestArgs, sender: Sender<f64>) -> Result<(), String> {
        for value in [1.0, 2.0, args.last / args.parts] {
            sender.send(value)?;
        }
        self.kept = Some(sender);
        Ok(())
    }

    fn sent(&mut self, _: &Context, _: SentArgs) -> Result<f64, String> {
        Ok(self.sent.load(SeqCst).into())
    }

    fn owner(&mut self, context: &Context, _: OwnerArgs) -> Result<f64, String> {
        Ok(context.app_window().map_or(-1.0, |window| window as usize as f64))
    }
}
"#;

const DECLARED: &str = "module:
  stream beats(count: number): number lossless(2)
  stream newest(last: number, parts: number): number latest-value
  read sent() -> number
  read owner() -> number
";

extern "C" fn window() -> *mut c_void {
    4660 as _
}

extern "C" fn no_window() -> *mut c_void {
    std::ptr::null_mut()
}

/// Every host builds the provider as Windows does, the one that takes its streams.
#[test]
#[ignore = "hourly: builds a module's library with Cargo"]
fn a_rust_provider_sends_streams_from_its_own_library() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let files = [
        (
            "app.json",
            r#"{"app":{"id":"org.example.clock"},"packages":["local/clock"]}"#,
        ),
        ("modules/clock/module.contract", DECLARED),
        ("modules/clock/rust/lib.rs", STREAMS),
    ];
    write(app, &files);
    let schema = local::load(app, "local/clock", Target::Windows).unwrap();
    let library = desktop::Library::select(&schema, Target::Windows, "digest");
    let library = library.unwrap().unwrap();
    library
        .build(app, &app.join("target"), &triple(), app)
        .unwrap();
    let mut service = Library::new(app.join(library.file()), library.build, Some(window));

    let policy = |name: &str| {
        schema
            .streams
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .contract
    };
    let mut open = |name: &str, fields: &[(&str, f64)]| {
        let (output, line, _) = super::super::stream::tests::output(policy(name));
        let mut context = context(Some(app));
        context.output = Some(Arc::new(output));
        let fields = fields
            .iter()
            .map(|&(name, value)| (name.into(), value.into()));
        service.invoke(&context, name, &fields.collect()).unwrap();
        line
    };
    let ended = |line| until(|| Arc::strong_count(line) == 1);

    assert_eq!(policy("beats"), StreamContract::Lossless { capacity: 2 });
    let line = open("beats", &[("count", 7.)]);
    let mut beats = Vec::new();
    assert!(until(|| {
        let (first, values) = line.take();
        assert!(values.len() <= 2 && first == beats.len() as u64 + 1);
        beats.extend(values.into_iter().map(Result::unwrap));
        beats.len() == 7
    }));
    assert_eq!(beats, [1., 2., 3., 4., 5., 6., 7.].map(Value::Number));
    // A thread that panics ends its stream, and the hooks go with it.
    assert!(ended(&line) && app.join("unheard").exists());

    let line = open("beats", &[("count", 1e6)]);
    let newest = open("newest", &[("last", 9.), ("parts", 2.)]);
    assert_eq!(newest.take(), (1, vec![Ok(Value::Number(4.5))]));
    assert!(!app.join("closed").exists());
    line.close();
    assert!(ended(&line) && app.join("closed").exists());

    // JSON has no infinite number.
    let endless = open("newest", &[("last", 1.), ("parts", 0.)]);
    assert!(ended(&newest));
    assert!(matches!(endless.take(), (1, values) if matches!(values[..], [Err(_)])));
    let sent = service.invoke(&context(None), "sent", &Fields::new());
    assert!(sent
        .unwrap()
        .as_f64()
        .is_some_and(|sent| (7. ..=9.).contains(&sent)));
    for (window, owner) in [
        (Some(window as _), 4660.),
        (Some(no_window as _), -1.),
        (None, -1.),
    ] {
        let mut service = Library::new(app.join(library.file()), library.build, window);
        let answer = service.invoke(&context(None), "owner", &Fields::new());
        assert_eq!(answer.unwrap(), owner);
    }
    assert!(Arc::strong_count(&endless) > 1);
    drop(service);
    assert!(ended(&endless));
}

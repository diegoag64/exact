//! Two windows of the signed-in release editor over one origin, with one Keychain, one provider
//! and one carrier (LLP 1172.009.001). Each scenario runs with every fault that it must notice.
use super::*;
use crate::carrier::{Request, SendDone};
use crate::view::{
    exact_account_view_error, exact_account_view_free, exact_account_view_run,
    exact_account_view_take,
};
use crate::windows::Mount;
use exact_engine_api::Engine as _;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;
use support::{acknowledge, post, Backend, Loopback, Signal, World};

#[path = "../tests/support/mod.rs"]
mod support;

/// A fault of the origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Seed {
    #[default]
    None,
    /// A cancelled request is known by its ticket alone.
    ByTicket,
    /// A closed window's requests go on.
    KeepsRequests,
    /// A window keeps its view when the login changes.
    LeavesOneOut,
}

const A: u64 = 3;
const B: u64 = 4;
const BOUND: Duration = Duration::from_secs(60);

/// The app: its windows and the mount that each has a view of.
struct App {
    origin: AccountOrigin<Backend, NativeDirectory, Many>,
    carrier: Arc<Loopback>,
    signal: Arc<Signal>,
    views: BTreeMap<u64, u64>,
    /// How often the login changed and every view was taken out.
    left: usize,
    /// Requests that the provider answers only when it is told to, whatever is cancelled.
    late: Vec<(Request, SendDone)>,
}

impl App {
    /// Two windows that open while the start thread still reads the store.
    fn launch(world: &World) -> Self {
        let (origin, carrier, signal) = world.begins(None);
        let views = BTreeMap::new();
        let mut app = Self {
            origin,
            carrier,
            signal,
            views,
            left: 0,
            late: Vec::new(),
        };
        app.open(A);
        app.open(B);
        app.settle();
        app
    }

    /// The windows signed in as acct-a, each with its profile request held by the carrier.
    fn signed_in(world: &World, seed: Seed) -> Self {
        let mut app = Self::launch(world);
        app.carrier.hold.store(true, SeqCst);
        app.carrier.pick("acct-a");
        app.press(A, "sign-in");
        assert_eq!(app.states(), ["signed-in"; 2]);
        app.origin.shown.seed = seed;
        app
    }

    fn open(&mut self, id: u64) {
        self.open_at(id, "/");
    }

    fn open_at(&mut self, id: u64, url: &str) {
        self.origin.open_window(id, url);
        self.views.insert(id, 0);
    }

    fn close(&mut self, id: u64) {
        self.origin.close_window(id);
        self.views.remove(&id);
        self.settle();
    }

    /// One turn of the host: pump, take the views out when the login changed, and present.
    fn turn(&mut self) {
        self.origin.pump();
        let mounts: BTreeMap<_, _> = (self.views.keys())
            .map(|&id| (id, self.origin.mount_in(id)))
            .collect();
        if self.origin.leaving() {
            assert!(
                mounts.values().all(|mount| *mount == 0),
                "a window keeps its view: {mounts:?}"
            );
            self.left += 1;
            self.origin.views_gone();
        }
        self.views = mounts;
        for (_, mount) in self.views.iter().filter(|(_, mount)| **mount != 0) {
            acknowledge(self.origin.engine_for(*mount).unwrap());
        }
    }

    fn settle(&mut self) {
        let deadline = Instant::now() + BOUND;
        loop {
            let seen = self.signal.count();
            self.turn();
            let waiting = self.origin.outstanding() > self.carrier.held() + self.late.len();
            let door = self.origin.door.as_ref().is_some_and(|door| door.settled());
            let shown = self.views.values().all(|mount| *mount != 0);
            if !waiting && shown && door && self.signal.count() == seen {
                return;
            }
            assert!(Instant::now() < deadline, "the origin never settled");
            let soon = Instant::now() + Duration::from_millis(5);
            self.signal
                .after(seen, self.origin.deadline().map_or(soon, |at| at.min(soon)));
        }
    }

    fn engine(&mut self, id: u64) -> &mut AccountEngine {
        self.origin.engine_for(self.views[&id]).unwrap()
    }

    fn press(&mut self, id: u64, control: &str) {
        post(self.engine(id), control, None);
        self.settle();
    }

    fn add(&mut self, id: u64, title: &str) {
        post(self.engine(id), "draft", Some(title));
        self.press(id, "add");
    }

    fn states(&mut self) -> Vec<String> {
        self.each(|engine| support::account(engine).0)
    }

    /// What each window shows of the provider's answer.
    fn profiles(&mut self) -> Vec<Option<String>> {
        self.each(|engine| support::profile(engine))
    }

    fn notes(&mut self) -> Vec<Vec<String>> {
        self.each(support::titles)
    }

    fn each<T>(&mut self, read: impl Fn(&mut AccountEngine) -> T) -> Vec<T> {
        let ids: Vec<_> = self.views.keys().copied().collect();
        ids.into_iter().map(|id| read(self.engine(id))).collect()
    }

    /// The request that window `id` has in flight, and its ticket.
    fn asked(&self, id: u64) -> (u64, exact_engine_api::Ticket) {
        let mut flights = self.origin.in_flight.iter();
        let found = flights.find_map(|(request, flight)| {
            let (window, ticket) = flight.asked?;
            (window == id).then_some((*request, ticket))
        });
        found.expect("the window asks for its profile")
    }

    fn view(&mut self, id: u64) -> *mut c_void {
        // SAFETY: each scenario frees its views before the origin goes.
        unsafe { AccountOrigin::view_in((&mut self.origin).into(), id) }
    }
}

/// A view whose engine is no longer shown is refused; then it is freed.
fn refused(view: *mut c_void) {
    let mut len = 0;
    // SAFETY: the origin made the view and is live; the text is lent until its next call.
    let why = unsafe {
        assert!(!exact_account_view_run(view));
        let why = exact_account_view_error(view, &mut len);
        std::str::from_utf8(std::slice::from_raw_parts(why, len)).unwrap()
    };
    assert!(why.starts_with("StaleGeneration"), "{why}");
    // SAFETY: nothing calls the view again.
    unsafe { exact_account_view_free(view) };
}

/// `scenario` passes as built, and fails under each of `seeds` for the reason beside it.
fn seeded(scenario: impl Fn(Seed), seeds: &[(Seed, &str)]) {
    scenario(Seed::None);
    for (seed, reason) in seeds {
        let failed = catch_unwind(AssertUnwindSafe(|| scenario(*seed)));
        let why = failed.expect_err("a fault is noticed");
        let why = why.downcast::<String>().expect("a formatted reason");
        assert!(
            why.contains(reason),
            "{seed:?} is noticed for {reason:?}: {why}"
        );
    }
}

/// The editor with a button `hush`, after which its window asks for no profile.
fn hushing() -> World {
    let added = [
        ("  resource account = ", "  state hushed = false\n"),
        (" as shape Profile else", " && !hushed"),
        ("  action home:\n", "  action hush:\n    hushed = true\n"),
        (
            "        button \"Sign out\"",
            "        button \"Hush\" press=hush testId=\"hush\"\n",
        ),
    ];
    World::new().with(false, &added)
}

#[test]
fn a_window_cancels_its_own_request_and_no_other_with_the_same_ticket() {
    seeded(
        |seed| {
            let world = hushing();
            let mut app = App::signed_in(&world, seed);
            let ((a, ticket), (_, same)) = (app.asked(A), app.asked(B));
            assert_eq!(ticket, same, "the engines number their requests alike");
            app.press(A, "hush");
            assert_eq!(
                app.carrier.cancels(),
                [a],
                "the requests that were cancelled"
            );
            app.carrier.release();
            app.settle();
            let b = Some("acct-a".to_owned());
            assert_eq!(app.profiles()[1], b);
        },
        &[(Seed::ByTicket, "the requests that were cancelled")],
    );
}

#[test]
fn a_closed_window_ends_its_requests_and_leaves_the_others() {
    seeded(
        |seed| {
            let world = World::new();
            let mut app = App::signed_in(&world, seed);
            app.add(A, "from A");
            let (a, _) = app.asked(A);
            let view = app.view(A);
            app.close(A);
            assert_eq!(
                app.carrier.cancels(),
                [a],
                "the requests of the closed window"
            );
            refused(view);
            app.carrier.release();
            app.open(5);
            app.settle();
            assert_eq!(app.states(), ["signed-in"; 2]);
            assert_eq!(
                app.profiles(),
                [Some("acct-a".into()), Some("acct-a".into())]
            );
            assert_eq!(app.notes(), [["from A"]; 2]);
        },
        &[(Seed::KeepsRequests, "the requests of the closed window")],
    );
}

#[test]
fn every_window_leaves_at_a_sign_out_and_a_late_answer_reaches_no_one() {
    seeded(
        |seed| {
            let world = World::new();
            let mut app = App::signed_in(&world, seed);
            app.add(A, "from A");
            let (a, b) = (app.asked(A).0, app.asked(B).0);
            app.late = std::mem::take(&mut *app.carrier.held.lock().unwrap());
            let old = [app.view(A), app.view(B)];
            let left = app.left;
            app.press(B, "sign-out");
            assert_eq!(app.left, left + 1);
            assert_eq!(app.states(), ["signed-out"; 2]);
            assert_eq!(app.carrier.cancels(), [a, b]);
            app.carrier.pick("acct-b");
            app.press(B, "sign-in");
            app.carrier.release();
            app.settle();
            let stale = app.origin.stale();
            for (request, done) in std::mem::take(&mut app.late) {
                app.carrier.send(request, done);
            }
            app.settle();
            assert_eq!(app.origin.stale(), stale + 2);
            assert_eq!(
                app.profiles(),
                [Some("acct-b".into()), Some("acct-b".into())]
            );
            assert_eq!(app.notes(), [[""; 0]; 2]);
            // A menu can keep a view on the stack past its login: it is freed later.
            old.into_iter().for_each(refused);
        },
        &[(Seed::LeavesOneOut, "a window keeps its view")],
    );
}

#[test]
fn windows_that_wait_for_the_start_open_from_its_read() {
    let world = World::local();
    let mut app = App::launch(&world);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    app.add(B, "first");
    drop(app);
    world.let_go();
    let here = std::thread::current().id();
    let calls = || {
        let all = world.keychain.threads.lock().unwrap();
        all.iter().filter(|(_, thread)| *thread == here).count()
    };
    let before = calls();
    let (mut origin, _carrier, signal) = world.begins::<Many>(None);
    for id in [A, B] {
        origin.open_window(id, "/");
    }
    let deadline = Instant::now() + BOUND;
    while !origin.active() {
        let seen = signal.count();
        origin.pump();
        if !origin.active() {
            signal.after(seen, deadline);
        }
        assert!(Instant::now() < deadline, "the origin never opened");
    }
    assert!(origin.partition().is_some());
    assert_eq!(calls(), before, "Keychain calls on the pumping thread");
}

#[test]
fn a_window_that_closes_ends_its_sign_in_at_once() {
    let world = World::local();
    let mut app = App::launch(&world);
    app.carrier.hold_tokens.store(true, SeqCst);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    let held = app.carrier.held_tokens();
    assert_eq!(held.len(), 1);
    app.origin.close_window(A);
    assert_eq!(app.carrier.cancels(), held);
}

#[test]
fn a_window_whose_partition_is_refused_shows_its_engine_again() {
    let (mut mount, mut count) = (Mount::default(), 0);
    let (outside, inside) = (Some((7, Phase::Outside)), Some((7, Phase::Inside)));
    assert!(mount.follow(outside, false, &mut count));
    assert_eq!(mount.id, 1);
    assert!(mount.follow(inside, false, &mut count));
    assert_eq!(mount.id, 0, "its first read has not landed");
    assert!(!mount.follow(inside, false, &mut count));
    assert!(mount.follow(outside, false, &mut count));
    assert_eq!(mount.id, 2);
    assert!(mount.follow(inside, true, &mut count));
    assert_eq!(mount.id, 3);
}

#[test]
fn a_window_that_the_app_asks_for_is_the_hosts_to_open() {
    let world = World::with_another_window();
    let mut app = App::launch(&world);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    let view = app.view(A);
    post(app.engine(A), "another", None);
    // SAFETY: the origin made the view and is live.
    let revision = unsafe { exact_account_view_take(view) };
    if !revision.is_null() {
        // SAFETY: the entry gives the revision to its caller.
        drop(unsafe { Box::from_raw(revision.cast::<exact_scene::Revision>()) });
    }
    // SAFETY: nothing calls the view again.
    unsafe { exact_account_view_free(view) };
    assert_eq!(app.engine(A).url(), "/", "the window that asked stays");
    let intent = app.engine(A).pop_window_intent();
    let Some(exact_engine_api::WindowIntent::Open { url, .. }) = intent else {
        panic!("the app asked for no window: {intent:?}");
    };
    app.open_at(5, &url);
    app.settle();
    assert_eq!(app.engine(5).url(), "/notes/other");
    assert_eq!(app.engine(A).url(), "/");
    app.press(B, "sign-out");
    assert_eq!(
        app.engine(5).url(),
        "/",
        "the place of the login that ended"
    );
}

#[test]
fn the_sheet_belongs_to_the_window_that_signs_in() {
    let world = World::local();
    let mut app = App::launch(&world);
    assert_eq!(app.origin.signing_in(), 0);
    app.carrier.hold_tokens.store(true, SeqCst);
    app.carrier.pick("acct-a");
    app.press(B, "sign-in");
    assert_eq!(app.origin.signing_in(), B);
    app.carrier.release();
    app.settle();
    assert_eq!(
        (app.origin.signing_in(), app.states()),
        (0, vec!["signed-in".into(); 2])
    );
}

#[test]
fn quitting_saves_what_every_window_added() {
    let world = World::local();
    let mut app = App::launch(&world);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");
    for (id, title) in [(A, "from A"), (B, "from B")] {
        post(app.engine(id), "draft", Some(title));
        post(app.engine(id), "add", None);
    }
    app.origin.finish(BOUND);
    assert_eq!(app.origin.phase(), Some(Phase::Outside));
    drop(app);
    let mut notes = App::launch(&world).notes();
    notes.iter_mut().for_each(|titles| titles.sort());
    assert_eq!(notes, [["from A", "from B"]; 2]);
}

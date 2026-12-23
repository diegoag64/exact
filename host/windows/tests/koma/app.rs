use super::*;
use exact_windows::{
    screen_capture::{Rect, Still},
    Display, Input,
};
use std::sync::mpsc;

impl App {
    fn new<H: Send + 'static>(
        start: impl FnOnce(Reply) -> Result<H, String> + Send + UnwindSafe + 'static,
    ) -> Self {
        Self {
            start: Some(Box::new(move |reply| Ok(Box::new(start(reply)?)))),
            request: None,
        }
    }
}

const SHORTCUT: &str = App::GLOBAL_SHORTCUT.unwrap();

fn sample() -> Snapshot {
    let left = Rect {
        left: -6,
        top: -1,
        right: 0,
        bottom: 2,
    };
    let right = Rect {
        left: 0,
        top: 0,
        right: 4,
        bottom: 2,
    };
    Snapshot {
        pointer: (-3, 1),
        displays: vec![
            Still {
                bounds: left,
                dpi: 144,
                bgra: vec![1; 72],
            },
            Still {
                bounds: right,
                dpi: 96,
                bgra: vec![2; 32],
            },
        ],
    }
}

#[test]
fn seeded_capture_failure_leaves_no_snapshot_and_spends_consent() {
    let manifest: serde_json::Value = serde_json::from_str(App::MANIFEST.unwrap()).unwrap();
    assert_eq!(
        manifest["grants"],
        serde_json::json!(["device.global-shortcuts"])
    );
    let grants = AppGrantPolicy::parse_json(include_str!("../../../../apps/koma/grants.json"))
        .unwrap()
        .app;
    let permits = |op: &str| {
        grants.permits(&exact_grants::Operation::NativeModule {
            module: "screen-capture".into(),
            op: op.into(),
        })
    };
    assert!(permits("captureScreens"));
    assert!(!permits("record"));

    // The worker can report a failure, and Windows can refuse to start it.
    for started in [true, false] {
        let app = App::new(move |reply| {
            if started {
                reply.deliver()(Err(windows_core::Error::empty()));
                return Ok(());
            }
            Err("No worker".into())
        });
        let mut display = Display::with_calls(plan().unwrap(), app, (640, 480), 96, || {}).unwrap();
        let buttons = display.targets().watch_buttons();
        let show = |f, _| Ok(f);
        display.dispatch(Input::Expose, show).unwrap();
        let click = buttons.invoke(buttons.current()[0].id).unwrap();
        display.deliver(click, show).unwrap();
        display.dispatch(Input::Tick, show).unwrap();
        assert_eq!(
            display.host.text("status").as_deref(),
            Some("Capture failed. Restart Koma to retry.")
        );
        assert!(buttons.shortcut(SHORTCUT).is_none());
    }
}

#[test]
fn seeded_a_retired_call_ends_only_its_own_request() {
    let mut app = App::new(|_| Err::<Arc<()>, _>(String::new()));
    let handle = Arc::new(());
    let request = Arc::new(Request {
        answer: Mutex::new(None),
        snapshot: OnceLock::new(),
    });
    let kept = Arc::downgrade(&request);
    app.request = Some((7, Some(AssertUnwindSafe(Box::new(handle.clone()))), request));
    app.cancel(8);
    assert!(kept.upgrade().is_some() && Arc::strong_count(&handle) == 2);
    app.cancel(7);
    assert!(kept.upgrade().is_none() && Arc::strong_count(&handle) == 1);
}

#[test]
fn seeded_shortcut_captures_once_and_retires_with_its_window() {
    for close in [true, false] {
        let (send, recv) = mpsc::channel();
        let handle = Arc::new(());
        let held = handle.clone();
        let app = App::new(move |reply| {
            send.send(reply).unwrap();
            Ok(held)
        });
        let mut display = Display::with_calls(plan().unwrap(), app, (640, 480), 96, || {}).unwrap();
        let buttons = display.targets().watch_buttons();
        let show = |f, _| Ok(f);
        display.dispatch(Input::Expose, show).unwrap();
        assert!(recv.try_recv().is_err());
        assert!(buttons.shortcut("PrintScreen").is_none());
        let activate = buttons.shortcut(SHORTCUT).unwrap();
        let stale = buttons.shortcut(SHORTCUT).unwrap();
        display.deliver(activate, show).unwrap();
        let reply = recv.try_recv().unwrap();
        display.deliver(stale, show).unwrap();
        assert!(buttons.shortcut(SHORTCUT).is_none());
        assert_eq!(display.host.text("status").as_deref(), Some("Capturing"));
        assert_eq!(
            Arc::strong_count(&handle),
            2,
            "the session keeps the capture"
        );
        if close {
            drop(display);
            assert_eq!(Arc::strong_count(&handle), 1, "closing ends the capture");
            assert!(!reply.finish(Ok(sample())));
        } else {
            let pending = reply.clone();
            reply.deliver()(Ok(sample()));
            let request = pending.0.upgrade().unwrap();
            assert!(!pending.finish(Err("late failure".into())));
            let snapshot = request.snapshot.get().unwrap();
            let [left, right] = snapshot.displays.as_slice() else {
                panic!("partial capture")
            };
            assert_eq!(left.desktop_edge(2., 2.), Some((-3, 2)));
            assert_eq!(right.desktop_edge(2., 2.), Some((2, 2)));
            assert_eq!((left.bgra[0], right.bgra[0]), (1, 2));
            display.dispatch(Input::Tick, show).unwrap();
            assert_eq!(
                display.host.text("status").as_deref(),
                Some("Displays: 2. Pointer on display 1 at pixel (3, 2), 144 DPI.")
            );
        }
    }
}

use super::*;
use std::time::{Duration, Instant};

const APP: &str = r#"routes nav:
  home "/"
type Page = { restores: number, visibilityState: string }
component App:
  resource page = exactPage() as shape Page
  state waiting = 1
  state muted = false
  state tried = 0
  state off = false
  action other:
    openWindow(path("home"), reuse=false)
  action disable:
    off = !off
  action show:
    focus()
  action away:
    tried = tried + 1
    hideWindow()
  action more:
    waiting = waiting + 1
  action mute:
    muted = !muted
  view:
    column:
      button -exact-menu="status" aria-label="Sessions" title=`${waiting} waiting` popovertarget="tools" press=show disabled=off testId="item":
        image (muted ? "assets/dot.png" : waiting == 2 ? "assets/ink.svg" : "symbol:star-fill") width=16 height=16
      column id="tools" popover="auto" role="menu":
        button "Show _window" press=show popovertarget="tools" popovertargetaction="hide"
        hr
        button "Mute" press=mute popovertarget="tools" popovertargetaction="hide" aria-checked=muted
        button "More" press=more popovertarget="tools" popovertargetaction="hide" disabled=muted
        button "Other" press=other popovertarget="tools" popovertargetaction="hide"
      image "assets/dot.png" width=16 height=16
      text `Tried ${tried}`
      text `Back ${page.restores} ${page.visibilityState}`
      button "Hide" press=away
      button "Off" press=disable
"#;

/// A panel on the session bus.
struct Panel {
    bus: DBusConnection,
    context: glib::MainContext,
    item: Rc<RefCell<Option<String>>>,
    owner: Rc<RefCell<Option<gio::OwnerId>>>,
    /// Stop before the answer to the app's next question.
    leaves: Rc<Cell<bool>>,
}

impl Panel {
    fn new(context: &glib::MainContext) -> Self {
        let address =
            gio::dbus_address_get_for_bus_sync(gio::BusType::Session, gio::Cancellable::NONE);
        let flags = Flags::AUTHENTICATION_CLIENT | Flags::MESSAGE_BUS_CONNECTION;
        let bus = DBusConnection::for_address_sync(
            &address.unwrap(),
            flags,
            None,
            gio::Cancellable::NONE,
        )
        .unwrap();
        let node = gio::DBusNodeInfo::for_xml(
            r#"<node><interface name="org.kde.StatusNotifierWatcher">
            <method name="RegisterStatusNotifierItem"><arg type="s"/></method>
            <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
            </interface></node>"#,
        )
        .unwrap();
        let item = Rc::new(RefCell::default());
        let registered = item.clone();
        let (owner, leaves) = (
            Rc::<RefCell<Option<_>>>::default(),
            Rc::<Cell<bool>>::default(),
        );
        let (named, leaving) = (owner.clone(), leaves.clone());
        bus.register_object(WATCHER_PATH, &node.lookup_interface(WATCHER).unwrap())
            .method_call(move |_, _, _, _, _, args, reply| {
                registered.replace(args.child_value(0).get::<String>());
                reply.return_value(None);
            })
            .property(move |_, _, _, _, _| {
                if leaving.take() {
                    gio::bus_unown_name(named.take().unwrap());
                }
                true.to_variant()
            })
            .build()
            .unwrap();
        Self {
            bus,
            context: context.clone(),
            item,
            owner,
            leaves,
        }
    }

    fn open(&mut self) {
        let flags = gio::BusNameOwnerFlags::NONE;
        let owner =
            gio::bus_own_name_on_connection(&self.bus, WATCHER, flags, |_, _| {}, |_, _| {});
        self.owner.replace(Some(owner));
        self.until("a registration", |p| p.item.borrow().is_some());
    }

    fn quit(&mut self) {
        gio::bus_unown_name(self.owner.take().unwrap());
        self.item.take();
    }

    fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(start.elapsed() < Duration::from_secs(20), "no {what}");
            self.context.iteration(false);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Time for a wrong effect to show.
    fn rest(&self) {
        let start = Instant::now();
        self.until("rest", |_| start.elapsed() > Duration::from_millis(500));
    }

    fn call(&self, path: &str, interface: &str, method: &str, args: Variant) -> Variant {
        let item = self.item.borrow().clone();
        let (none, wait) = (gio::DBusCallFlags::NONE, 5000);
        self.bus
            .call_sync(
                item.as_deref(),
                path,
                interface,
                method,
                Some(&args),
                None,
                none,
                wait,
                gio::Cancellable::NONE,
            )
            .unwrap()
    }

    /// Each row's number, label, whether it can be chosen and whether it is on.
    fn menu(&self) -> Vec<(i32, String, bool, bool)> {
        let args = (0i32, -1i32, Vec::<String>::new()).to_variant();
        let reply = self.call(MENU_PATH, MENU, "GetLayout", args);
        let rows = reply.child_value(1).child_value(2);
        let row = |row: Variant| {
            let (id, p, _): (i32, Properties, Vec<Variant>) = row.as_variant()?.get()?;
            let label = p.get("label").and_then(|v| v.get()).unwrap_or_default();
            let enabled = p.get("enabled").is_none_or(|v| v.get() == Some(true));
            Some((id, label, enabled, p.contains_key("toggle-state")))
        };
        rows.iter().filter_map(row).collect()
    }

    fn click(&self, label: &str) {
        let id = self
            .menu()
            .into_iter()
            .find(|row| row.1 == label)
            .unwrap()
            .0;
        let args = (id, "clicked", 0i32.to_variant(), 0u32).to_variant();
        self.call(MENU_PATH, MENU, "Event", args);
    }

    fn read(&self, property: &str) -> Variant {
        let args = (ITEM, property).to_variant();
        let reply = self.call(ITEM_PATH, "org.freedesktop.DBus.Properties", "Get", args);
        reply.child_value(0).as_variant().unwrap()
    }

    fn tip(&self) -> String {
        self.read("ToolTip").child_value(2).get().unwrap()
    }

    /// The middle of the smaller picture, or nothing for a name in the theme.
    fn dot(&self) -> Option<[u8; 4]> {
        let drawn: Vec<Pixels> = self.read("IconPixmap").get().unwrap();
        let at = (11 * 22 + 11) * 4;
        drawn.first()?.2[at..at + 4].try_into().ok()
    }

    /// The app asks for a panel after it registers, so a first try can be too early.
    fn put_away(&self) {
        self.until("hidden window", |_| !hide());
    }

    fn window(&self, visible: bool) {
        let shown = |_: &Self| on_gtk(|w| w.is_visible()) == visible;
        self.until(&format!("window with visible={visible}"), shown);
    }
}

fn on_gtk<T: Send + 'static>(run: impl Fn(&Window) -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    glib::MainContext::default().invoke(move || {
        let window = Window::list_toplevels().into_iter().next();
        if let Some(window) = window.and_downcast::<Window>() {
            let _ = tx.send(run(&window));
        }
    });
    rx.recv().unwrap()
}

fn find(from: &impl IsA<Widget>, wanted: impl Fn(&Widget) -> bool) -> Option<Widget> {
    let mut widgets = vec![from.clone().upcast()];
    while let Some(widget) = widgets.pop() {
        if widget.is_mapped() && wanted(&widget) {
            return Some(widget);
        }
        let children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
        widgets.extend(children);
    }
    None
}

fn says(from: &impl IsA<Widget>, text: &str) -> bool {
    let says = |w: &Widget| w.downcast_ref::<Label>().is_some_and(|l| l.text() == text);
    find(from, says).is_some()
}

/// Press a button of the page. Returns whether the window shows it.
fn press(label: &'static str) -> bool {
    on_gtk(move |window| {
        let named = |w: &Widget| w.is::<Button>() && says(w, label);
        let button = find(window, named).and_downcast::<Button>();
        button.inspect(|b| b.emit_clicked()).is_some()
    })
}

fn hide() -> bool {
    press("Hide")
}

fn windows() -> usize {
    on_gtk(|_| {
        Window::list_toplevels()
            .iter()
            .filter(|w| w.is_visible())
            .count()
    })
}

fn operate(context: &glib::MainContext) {
    let mut panel = Panel::new(context);
    panel.until("page", |_| hide());
    // The page shows the attempt only after the window has answered it.
    panel.until("attempt", |_| on_gtk(|w| says(w, "Tried 1")));
    panel.window(true);
    panel.open();
    panel.put_away();
    panel.click("Show __window");
    panel.window(true);
    panel.until("returned page", |_| on_gtk(|w| says(w, "Back 1 visible")));
    rows(&panel);
    icon(&panel);
    disabled(&panel);
    returns(&mut panel);
    late_answer(&mut panel);
    second_window(&panel);
    panel.put_away();
    panel.click("Quit");
}

fn rows(panel: &Panel) {
    let labels = panel.menu().into_iter().map(|row| row.1);
    let written = ["Show __window", "", "Mute", "More", "Other", "", "Quit"];
    assert!(labels.eq(written));
    panel.put_away();
    let before = panel.menu();
    panel.click("Mute");
    panel.until("check mark", |p| p.menu()[2].3);
    let after = panel.menu();
    assert!(!after[3].2, "More is disabled");
    assert_eq!(before[2].0, after[2].0, "a row keeps its number");
    panel.click("Mute");
    panel.until("no check mark", |p| !p.menu()[2].3);
    panel.click("Show __window");
    panel.window(true);
}

/// The page has painted the photograph before the panel asks for it.
fn icon(panel: &Panel) {
    let dark = |on| on_gtk(move |w| w.settings().set_gtk_application_prefer_dark_theme(on));
    assert!(panel.dot().is_none(), "the theme has a star");
    panel.click("More");
    panel.until("new tip", |p| p.tip() == "2 waiting");
    panel.until("black drawing", |p| p.dot() == Some([255, 0, 0, 0]));
    dark(true);
    panel.until("white drawing", |p| p.dot() == Some([255; 4]));
    panel.click("Mute");
    panel.until("photograph", |p| p.dot() == Some([255, 255, 0, 0]));
    dark(false);
    panel.rest();
    assert_eq!(panel.dot(), Some([255, 255, 0, 0]));
    panel.click("Mute");
    panel.until("drawing", |p| p.dot() == Some([255, 0, 0, 0]));
}

fn disabled(panel: &Panel) {
    let rows = panel.menu();
    press("Off");
    panel.until("Quit alone", |p| p.menu().len() == 1);
    press("Off");
    panel.until("the rows", |p| p.menu() == rows);
}

fn returns(panel: &mut Panel) {
    on_gtk(|w| w.close());
    panel.window(false);
    let token = ("exact_TIME1",).to_variant();
    panel.call(ITEM_PATH, ITEM, "ProvideXdgActivationToken", token);
    panel.call(ITEM_PATH, ITEM, "Activate", (0i32, 0i32).to_variant());
    panel.window(true);

    on_gtk(|w| w.close());
    panel.window(false);
    panel.quit();
    panel.window(true);
    panel.open();
}

/// The panel says yes, but is gone when its answer arrives.
fn late_answer(panel: &mut Panel) {
    panel.put_away();
    panel.quit();
    panel.window(true);
    panel.leaves.set(true);
    panel.open();
    panel.until("the end of the panel", |p| !p.leaves.get());
    panel.rest();
    hide();
    panel.rest();
    panel.window(true);
    panel.item.take();
    panel.open();
}

fn second_window(panel: &Panel) {
    panel.click("Other");
    panel.until("two windows", |_| windows() == 2);
    panel.until("the second alone", |_| {
        on_gtk(|_| {
            for window in Window::list_toplevels() {
                let named = |w: &Widget| w.is::<Button>() && says(w, "Hide");
                let button = find(&window, named).and_downcast::<Button>();
                button.inspect(|b| b.emit_clicked());
            }
        });
        windows() == 1
    });
    panel.rest();
    assert_eq!(windows(), 1, "the second window has no icon");
    on_gtk(|_| {
        for window in Window::list_toplevels() {
            if window.is_visible() {
                window.downcast::<Window>().unwrap().close();
            }
        }
    });
    panel.until("no window", |_| windows() == 0);
    panel.click("Show __window");
    panel.until("the first window", |_| windows() == 1);
}

#[test]
#[ignore = "requires a GTK display and a session bus"]
fn seeded_a_status_item_keeps_the_app_without_its_window() {
    let plan = contract::compile(APP).unwrap();
    let root = tempfile::tempdir().unwrap();
    let id = r#"{"app": {"id": "dev.exact.tray", "name": "Tray"}}"#;
    std::fs::write(root.path().join("app.json"), id).unwrap();
    let assets = root.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let mut dot = png::Encoder::new(
        std::fs::File::create(assets.join("dot.png")).unwrap(),
        64,
        64,
    );
    dot.set_color(png::ColorType::Rgb);
    let red = [255, 0, 0].repeat(64 * 64);
    dot.write_header().unwrap().write_image_data(&red).unwrap();
    let ink = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M0 0h16v16H0z"/></svg>"#;
    std::fs::write(assets.join("ink.svg"), ink).unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    gtk4::init().unwrap();
    let panel = std::thread::spawn(|| {
        let context = glib::MainContext::new();
        let run = || context.with_thread_default(|| operate(&context)).unwrap();
        // The app would run on without its panel.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
            std::process::exit(101);
        }
    });
    windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(())).unwrap();
    panel.join().unwrap();
}

#[test]
fn seeded_the_page_leaves_a_status_item_to_the_panel() {
    let plan = contract::compile(APP).unwrap();
    assert!(Spec::read("dev.exact.tray", &plan).unwrap().quit);
    let links = api::window_links(&plan);
    let mut host: crate::Host =
        crate::Host::boot_product(plan, "/", (), (), (360, 280), links).unwrap();
    host.frame().unwrap();
    let item = host.find("item").unwrap();
    assert!(!host.stage().controls.iter().any(|c| c.node == item));
    let [status] = host.statuses() else {
        panic!("one item");
    };
    let (button, tip) = (status.button.clone(), status.tip.clone());
    assert_eq!((button.node, tip.as_str()), (item, "1 waiting"));
    host.press_placed(item, button.generation + 1).unwrap();
    assert_eq!(host.take_window(), None);
    host.press_placed(item, button.generation).unwrap();
    assert_eq!(host.take_window(), Some(true));

    let own = APP.replace(
        "    column:\n",
        "    column -exact-menu-remove=\"status-quit\":\n",
    );
    assert_ne!(own, APP);
    let plan = contract::compile(&own).unwrap();
    assert!(!Spec::read("dev.exact.tray", &plan).unwrap().quit);
}

#[test]
fn seeded_icon_pixels_are_straight_and_start_with_alpha() {
    let drawn = render(|cr, side| {
        cr.set_source_rgba(1., 0.5, 0., 0.5);
        cr.rectangle(0., 0., side / 2., side);
        cr.fill().ok()
    });
    let sizes = drawn.iter().map(|(w, h, bytes)| (*w, *h, bytes.len()));
    assert!(sizes.eq([(22, 22, 22 * 22 * 4), (44, 44, 44 * 44 * 4)]));
    let first = &drawn[0].2[..4];
    let close = |(a, b): (&u8, i16)| (i16::from(*a) - b).abs() <= 2;
    assert!(first.iter().zip([128, 255, 128, 0]).all(close), "{first:?}");
    assert_eq!(drawn[0].2[21 * 4..22 * 4], [0; 4]);
}

//! Status items over D-Bus: `org.kde.StatusNotifierItem` with a `com.canonical.dbusmenu`.
//! <https://www.freedesktop.org/wiki/Specifications/StatusNotifierItem/>
use super::*;
use crate::host::status::{Row, Status};
use exact_core_plan::vocab::PropId;
use glib::variant::{ObjectPath, ToVariant, Variant};
use gtk4::gio::{self, DBusConnection, DBusConnectionFlags as Flags};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const MENU_PATH: &str = "/MenuBar";
/// The sides that panels show at one and two pixels to a pixel.
const SIDES: [i32; 2] = [22, 44];
const QUIT: i32 = i32::MAX;

const INTERFACES: &str = r#"<node>
<interface name="org.kde.StatusNotifierItem">
  <property name="Category" type="s" access="read"/>
  <property name="Id" type="s" access="read"/>
  <property name="Title" type="s" access="read"/>
  <property name="Status" type="s" access="read"/>
  <property name="WindowId" type="i" access="read"/>
  <property name="IconName" type="s" access="read"/>
  <property name="IconPixmap" type="a(iiay)" access="read"/>
  <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
  <property name="ItemIsMenu" type="b" access="read"/>
  <property name="Menu" type="o" access="read"/>
  <method name="Activate"><arg type="i"/><arg type="i"/></method>
  <method name="SecondaryActivate"><arg type="i"/><arg type="i"/></method>
  <method name="ContextMenu"><arg type="i"/><arg type="i"/></method>
  <method name="Scroll"><arg type="i"/><arg type="s"/></method>
  <method name="ProvideXdgActivationToken"><arg type="s"/></method>
  <signal name="NewTitle"/><signal name="NewIcon"/><signal name="NewToolTip"/>
</interface>
<interface name="com.canonical.dbusmenu">
  <property name="Version" type="u" access="read"/>
  <property name="TextDirection" type="s" access="read"/>
  <property name="Status" type="s" access="read"/>
  <property name="IconThemePath" type="as" access="read"/>
  <method name="GetLayout"><arg type="i"/><arg type="i"/><arg type="as"/>
    <arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method>
  <method name="GetGroupProperties"><arg type="ai"/><arg type="as"/>
    <arg type="a(ia{sv})" direction="out"/></method>
  <method name="GetProperty"><arg type="i"/><arg type="s"/><arg type="v" direction="out"/></method>
  <method name="Event"><arg type="i"/><arg type="s"/><arg type="v"/><arg type="u"/></method>
  <method name="EventGroup"><arg type="a(isvu)"/><arg type="ai" direction="out"/></method>
  <method name="AboutToShow"><arg type="i"/><arg type="b" direction="out"/></method>
  <method name="AboutToShowGroup"><arg type="ai"/><arg type="ai" direction="out"/>
    <arg type="ai" direction="out"/></method>
  <signal name="LayoutUpdated"><arg type="u"/><arg type="i"/></signal>
</interface></node>"#;

/// Width, height and ARGB bytes, the most significant first and not premultiplied.
pub(super) type Pixels = (i32, i32, Vec<u8>);
type Properties = HashMap<String, Variant>;

/// A status item as the worker staged it.
#[derive(Clone, PartialEq)]
pub(super) struct Item {
    status: Status,
    /// A name in the icon theme, which the panel draws in its own colour.
    name: Option<&'static str>,
    pixels: Vec<Pixels>,
}

/// Reads the items of a staged frame. A photograph is scaled once.
#[derive(Default)]
pub(super) struct Reader(HashMap<(String, bool), Vec<Pixels>>);

impl Reader {
    pub fn read(
        &mut self,
        statuses: &[Status],
        view: &crate::paint::View<'_>,
        photos: &HashMap<u32, raster::Photo>,
        drawings: &HashMap<u32, vector::Graphic>,
        dark: bool,
    ) -> Vec<Item> {
        let old = std::mem::take(&mut self.0);
        if statuses.is_empty() {
            return Vec::new();
        }
        // The bar of GNOME Shell is dark under a light theme too.
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let dark = dark || desktop.split(':').any(|name| name == "GNOME");
        let ink = if dark {
            gdk::RGBA::WHITE
        } else {
            gdk::RGBA::BLACK
        };
        let mut face = |id: &u32| {
            let source = view.companion.nodes.get(id)?.image_source.clone();
            if let Some(name) = source.as_deref().and_then(api::symbol) {
                return Some((Some(name), Vec::new()));
            }
            if let Some(graphic) = drawings.get(id) {
                let draw = |cr: &_, side| graphic.draw(cr, side, side, dark, ink).ok();
                return Some((None, render(draw)));
            }
            let (photo, key) = (photos.get(id)?, (source?, dark));
            let drawn = old.get(&key).cloned();
            let drawn = drawn.unwrap_or_else(|| photo.icons(SIDES, dark, ink));
            if !drawn.is_empty() {
                self.0.insert(key, drawn.clone());
            }
            Some((None, drawn))
        };
        let mut item = |status: &Status| {
            let (name, pixels) = pictures(view.snapshot, status)
                .iter()
                .find_map(&mut face)
                .unwrap_or_default();
            Item {
                status: status.clone(),
                name,
                pixels,
            }
        };
        statuses.iter().map(&mut item).collect()
    }
}

/// The nodes in an item's button. The first picture among them is the icon.
pub(super) fn pictures<'a>(scene: &'a exact_scene::Snapshot, status: &Status) -> &'a [u32] {
    scene
        .item(status.button.node)
        .map_or(&[], |item| &item.children)
}

fn render(draw: impl Fn(&cairo::Context, f64) -> Option<()>) -> Vec<Pixels> {
    let one = |side| {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, side, side).ok()?;
        draw(&cairo::Context::new(&surface).ok()?, side.into())?;
        pixels(surface)
    };
    SIDES.into_iter().filter_map(one).collect()
}

/// Cairo stores premultiplied native words.
pub(super) fn pixels(mut surface: cairo::ImageSurface) -> Option<Pixels> {
    let size = (surface.width(), surface.height());
    let data = surface.data().ok()?;
    let straight = |word: &[u8; 4]| {
        let [a, rgb @ ..] = u32::from_ne_bytes(*word).to_be_bytes();
        let full = |c: u8| (u32::from(c) * 255 / u32::from(a.max(1))).min(255) as u8;
        let [r, g, b] = rgb.map(full);
        [a, r, g, b]
    };
    let bytes = data.as_chunks::<4>().0.iter().flat_map(straight).collect();
    Some((size.0, size.1, bytes))
}

/// What the presenter needs to show the app's items.
pub(super) struct Spec {
    pub id: String,
    /// The menu ends with a row that ends the app.
    pub quit: bool,
}

impl Spec {
    pub fn read(id: &str, plan: &exact_plan::Plan) -> Option<Self> {
        use exact_core_plan::BindingKey;
        let removes = |b: &exact_plan::BindingsRow| {
            b.is_prop(PropId::MenuRemove)
                && b.direct_text(plan)
                    .is_some_and(|s| s.split_whitespace().any(|w| w == "status-quit"))
        };
        api::status_item(plan).then(|| Self {
            id: id.into(),
            quit: !plan.bindings.iter().any(|b| removes(&b)),
        })
    }
}

struct Shared {
    window: Window,
    input: Sender<Action>,
    spec: Spec,
    /// A panel shows an item, so that the person can bring the window back.
    kept: Rc<Cell<bool>>,
    restores: Cell<u16>,
    hidden: Cell<bool>,
    token: RefCell<Option<String>>,
    quit: Box<dyn Fn()>,
    /// Go on without the paint of this frame, or of any frame.
    skip_paint: Box<dyn Fn(Option<u64>)>,
}

impl Shared {
    fn show(&self) {
        // Wayland raises a window only for the token of the person's click.
        if let Some(token) = self.token.take() {
            self.window.set_startup_id(&token);
        }
        self.window.present();
    }

    fn put_away(&self) -> bool {
        if self.kept.get() {
            self.window.set_visible(false);
        }
        self.kept.get()
    }

    /// Tell the page, whatever showed or hid the window.
    fn follow(&self) {
        let hidden = !self.window.is_visible();
        if hidden && !self.kept.get() || self.hidden.replace(hidden) == hidden {
            return;
        }
        if !hidden {
            self.restores.set(self.restores.get().saturating_add(1));
        }
        let _ = self.input.send(Action::Kept(hidden, self.restores.get()));
        if hidden {
            (self.skip_paint)(None);
        }
    }
}

/// One item on its own connection. A panel drops the item when that closes.
struct Export {
    item: RefCell<Item>,
    /// Menu row numbers. A row keeps its number while it lives, and no other row gets it.
    rows: RefCell<Vec<((u32, u32), i32)>>,
    last: Cell<i32>,
    revision: Cell<u32>,
    bus: DBusConnection,
    hosted: Cell<bool>,
    /// How often the panel was asked for. Only the last answer counts.
    asked: Cell<u32>,
}

fn text(value: &str) -> Variant {
    value.to_variant()
}

impl Export {
    fn number(&self) {
        let item = self.item.borrow();
        let live = item.status.menu.iter().flatten().map(key);
        let mut rows = self.rows.borrow_mut();
        rows.retain(|(row, _)| live.clone().any(|k| k == *row));
        for row in live {
            if !rows.iter().any(|(old, _)| *old == row) {
                self.last.set(self.last.get() + 1);
                rows.push((row, self.last.get()));
            }
        }
    }

    /// The menu in order. A line between rows has a number that no row gets.
    fn menu(&self, quit: bool) -> Vec<(i32, Properties)> {
        let item = self.item.borrow();
        let rows = self.rows.borrow();
        let line = |i: usize| {
            let line = Properties::from([("type".into(), text("separator"))]);
            (QUIT - 1 - i as i32, line)
        };
        let entry = |(i, row): (usize, &Option<Row>)| {
            let Some(row) = row else { return line(i + 1) };
            let id = rows.iter().find(|(old, _)| *old == key(row));
            let mut p = Properties::from([
                // One underscore marks an access key.
                ("label".into(), text(&row.name.replace('_', "__"))),
                ("enabled".into(), row.enabled.to_variant()),
            ]);
            if row.checked {
                p.insert("toggle-type".into(), text("checkmark"));
                p.insert("toggle-state".into(), 1i32.to_variant());
            }
            (id.map_or(0, |(_, id)| *id), p)
        };
        // A disabled button opens nothing. Quit is not the app's to disable.
        let written = item.status.menu.iter().enumerate();
        let shown = written.filter(|_| item.status.button.enabled);
        let mut menu: Vec<_> = shown.map(entry).collect();
        if quit {
            if !menu.is_empty() {
                menu.push(line(0));
            }
            menu.push((QUIT, [("label".into(), text("Quit"))].into()));
        }
        menu
    }

    fn property(&self, shared: &Shared, name: &str) -> Variant {
        let item = self.item.borrow();
        let status = &item.status;
        match name {
            "Category" => text("ApplicationStatus"),
            "Id" => text(&shared.spec.id),
            "Title" => text(&status.button.name),
            "Status" => text("Active"),
            "WindowId" => 0i32.to_variant(),
            "IconName" => text(item.name.unwrap_or_default()),
            "IconPixmap" => item.pixels.to_variant(),
            "ToolTip" => ("", Vec::<Pixels>::new(), &status.tip, "").to_variant(),
            "ItemIsMenu" => (!status.acts).to_variant(),
            _ => ObjectPath::try_from(MENU_PATH).unwrap().to_variant(),
        }
    }

    fn call(&self, shared: &Shared, method: &str, args: &Variant) {
        match method {
            "ProvideXdgActivationToken" => {
                shared.token.replace(args.child_value(0).get());
            }
            "Activate" => {
                let button = &self.item.borrow().status.button;
                let _ = shared
                    .input
                    .send(Action::Status(button.node, button.generation));
            }
            _ => {}
        }
    }

    fn clicked(&self, shared: &Shared, id: i32, event: &str) {
        if event != "clicked" {
            return;
        }
        if id == QUIT {
            return (shared.quit)();
        }
        if let Some(((node, generation), _)) = self.rows.borrow().iter().find(|(_, n)| *n == id) {
            let _ = shared.input.send(Action::Status(*node, *generation));
        }
    }

    fn call_menu(&self, shared: &Shared, method: &str, args: &Variant) -> Option<Variant> {
        let menu = || self.menu(shared.spec.quit);
        let none = Vec::<i32>::new;
        Some(match method {
            "GetLayout" => {
                let (parent, depth): (i32, i32) =
                    (args.child_value(0).get()?, args.child_value(1).get()?);
                let node = |id: i32, p: Properties, rows: Vec<Variant>| (id, p, rows);
                let layout = if parent == 0 {
                    let rows = menu().into_iter().filter(|_| depth != 0);
                    let rows = rows.map(|(id, p)| node(id, p, Vec::new()).to_variant());
                    let root = [("children-display".into(), text("submenu"))].into();
                    node(0, root, rows.collect())
                } else {
                    let (id, p) = menu().into_iter().find(|(id, _)| *id == parent)?;
                    node(id, p, Vec::new())
                };
                (self.revision.get(), layout).to_variant()
            }
            "GetGroupProperties" => {
                let ids: Vec<i32> = args.child_value(0).get()?;
                let wanted = |(id, _): &(i32, _)| ids.is_empty() || ids.contains(id);
                let rows: Vec<_> = menu().into_iter().filter(wanted).collect();
                (rows,).to_variant()
            }
            "GetProperty" => {
                let (id, name) = args.get::<(i32, String)>()?;
                let (_, p) = menu().into_iter().find(|(row, _)| *row == id)?;
                (p.get(&name)?.to_variant(),).to_variant()
            }
            "Event" => {
                let (id, event) = (args.child_value(0).get()?, args.child_value(1));
                self.clicked(shared, id, event.str()?);
                return Some(().to_variant());
            }
            "EventGroup" => {
                for (id, event, _, _) in args.get::<(Vec<(i32, String, Variant, u32)>,)>()?.0 {
                    self.clicked(shared, id, &event);
                }
                (none(),).to_variant()
            }
            "AboutToShow" => (false,).to_variant(),
            _ => (none(), none()).to_variant(),
        })
    }

    fn emit(&self, path: &str, interface: &str, signal: &str, args: Option<&Variant>) {
        let _ = self.bus.emit_signal(None, path, interface, signal, args);
    }

    fn replace(&self, item: Item) {
        let old = self.item.replace(item);
        let new = self.item.borrow();
        for (signal, changed) in [
            ("NewTitle", old.status.button.name != new.status.button.name),
            ("NewToolTip", old.status.tip != new.status.tip),
            (
                "NewIcon",
                (old.name, &old.pixels) != (new.name, &new.pixels),
            ),
        ] {
            if changed {
                self.emit(ITEM_PATH, ITEM, signal, None);
            }
        }
        let menu = |item: &Item| (item.status.button.enabled, item.status.menu.clone());
        if menu(&old) != menu(&new) {
            drop(new);
            self.number();
            self.revision.set(self.revision.get() + 1);
            let args = (self.revision.get(), 0i32).to_variant();
            self.emit(MENU_PATH, MENU, "LayoutUpdated", Some(&args));
        }
    }

    /// Ask the watcher for a panel. A watcher can run before any panel does.
    async fn hosted(&self, register: bool) -> Option<bool> {
        let ask = |path, interface, method, args: Variant| {
            let none = gio::DBusCallFlags::NONE;
            let to = Some(WATCHER);
            self.bus
                .call_future(to, path, interface, method, Some(&args), None, none, 5000)
        };
        if register {
            let args = (self.bus.unique_name()?.as_str(),).to_variant();
            ask(WATCHER_PATH, WATCHER, "RegisterStatusNotifierItem", args)
                .await
                .ok()?;
        }
        let args = (WATCHER, "IsStatusNotifierHostRegistered").to_variant();
        let reply = ask(WATCHER_PATH, "org.freedesktop.DBus.Properties", "Get", args).await;
        reply.ok()?.child_value(0).as_variant()?.get()
    }
}

fn key(row: &Row) -> (u32, u32) {
    (row.node, row.generation)
}

struct Placed {
    export: Rc<Export>,
    unwatch: Option<Box<dyn FnOnce()>>,
}

impl Drop for Placed {
    fn drop(&mut self) {
        self.unwatch.take().unwrap()();
        // Closing alone drops the reply to the click that ended the app.
        let _ = self.export.bus.flush_sync(gio::Cancellable::NONE);
        self.export.bus.close(gio::Cancellable::NONE, |_| {});
    }
}

/// Show or hide the app's window. Only the window that the launch opened has a tray.
pub(super) fn ask(tray: Option<&Tray>, show: bool) {
    if show {
        if let Some(tray) = tray {
            tray.shared.show();
        }
    } else if !tray.is_some_and(|tray| tray.shared.put_away()) {
        eprintln!(
            "hideWindow() did nothing, because no icon in a panel can bring this window back."
        );
    }
}

pub(super) struct Tray {
    shared: Rc<Shared>,
    items: Rc<RefCell<Vec<Placed>>>,
    failed: bool,
}

impl Tray {
    pub fn new(
        window: &Window,
        input: Sender<Action>,
        spec: Spec,
        kept: Rc<Cell<bool>>,
        quit: impl Fn() + 'static,
        skip_paint: impl Fn(Option<u64>) + 'static,
    ) -> Self {
        let shared = Rc::new(Shared {
            window: window.clone(),
            input,
            spec,
            kept,
            restores: Cell::default(),
            hidden: Cell::default(),
            token: RefCell::default(),
            quit: Box::new(quit),
            skip_paint: Box::new(skip_paint),
        });
        let shown = Rc::downgrade(&shared);
        window.connect_visible_notify(move |_| {
            if let Some(shared) = shown.upgrade() {
                shared.follow();
            }
        });
        let closing = Rc::downgrade(&shared);
        window.connect_close_request(move |_| {
            if closing.upgrade().is_some_and(|s| s.put_away()) {
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        Self {
            shared,
            items: Rc::default(),
            failed: false,
        }
    }

    /// Show the items of the frame with this receipt.
    pub fn update(&mut self, next: Vec<Item>, receipt: u64) {
        let same = |p: &Placed, item: &Item| {
            key(&p.export.item.borrow().status.button) == key(&item.status.button)
        };
        self.items
            .borrow_mut()
            .retain(|p| next.iter().any(|item| same(p, item)));
        for item in next {
            let old = self.items.borrow();
            if let Some(placed) = old.iter().find(|p| same(p, &item)) {
                if *placed.export.item.borrow() != item {
                    placed.export.replace(item);
                }
                continue;
            }
            drop(old);
            if self.failed {
                continue;
            }
            match self.export(item) {
                Ok(placed) => self.items.borrow_mut().push(placed),
                Err(error) => {
                    self.failed = true;
                    eprintln!("Could not show the status item: {error}");
                }
            }
        }
        refresh(&self.shared, &self.items);
        if self.items.borrow().is_empty() {
            return;
        }
        // A hidden or minimized window paints nothing, and the menu must go on.
        let wait = u32::from(self.shared.window.is_visible());
        let shared = Rc::downgrade(&self.shared);
        glib::timeout_add_seconds_local_once(wait, move || {
            if let Some(shared) = shared.upgrade() {
                (shared.skip_paint)(Some(receipt));
            }
        });
    }

    fn export(&self, item: Item) -> Result<Placed, glib::Error> {
        let none = gio::Cancellable::NONE;
        let address = gio::dbus_address_get_for_bus_sync(gio::BusType::Session, none)?;
        let flags = Flags::AUTHENTICATION_CLIENT | Flags::MESSAGE_BUS_CONNECTION;
        let bus = DBusConnection::for_address_sync(&address, flags, None, none)?;
        bus.set_exit_on_close(false);
        let export = Rc::new(Export {
            item: RefCell::new(item),
            rows: RefCell::default(),
            last: Cell::default(),
            revision: Cell::new(1),
            bus: bus.clone(),
            hosted: Cell::default(),
            asked: Cell::default(),
        });
        export.number();
        let node = gio::DBusNodeInfo::for_xml(INTERFACES)?;
        // The connection owns these closures, and dropping the item closes it.
        let (weak, shared) = (Rc::downgrade(&export), Rc::downgrade(&self.shared));
        let live = move || Some((weak.upgrade()?, shared.upgrade()?));
        let (calls, reads) = (live.clone(), live.clone());
        bus.register_object(ITEM_PATH, &node.lookup_interface(ITEM).unwrap())
            .method_call(move |_, _, _, _, method, args, reply| {
                if let Some((export, shared)) = calls() {
                    export.call(&shared, method, &args);
                }
                reply.return_value(None);
            })
            .property(move |_, _, _, _, name| {
                reads().map_or_else(|| text(""), |(e, shared)| e.property(&shared, name))
            })
            .build()?;
        let calls = live.clone();
        bus.register_object(MENU_PATH, &node.lookup_interface(MENU).unwrap())
            .method_call(move |_, _, _, _, method, args, reply| {
                match calls().and_then(|(e, shared)| e.call_menu(&shared, method, &args)) {
                    Some(value) if value.n_children() == 0 => reply.return_value(None),
                    Some(value) => reply.return_value(Some(&value)),
                    None => reply.return_dbus_error(
                        "org.freedesktop.DBus.Error.InvalidArgs",
                        "The menu has no such row",
                    ),
                }
            })
            .property(|_, _, _, _, name| match name {
                "Version" => 3u32.to_variant(),
                "TextDirection" => text("ltr"),
                "Status" => text("normal"),
                _ => Vec::<String>::new().to_variant(),
            })
            .build()?;
        let items = Rc::downgrade(&self.items);
        let check = move |register: Option<bool>| {
            let (Some((export, shared)), Some(items)) = (live(), items.upgrade()) else {
                return;
            };
            let turn = export.asked.get() + 1;
            export.asked.set(turn);
            glib::spawn_future_local(async move {
                let hosted = match register {
                    Some(register) => export.hosted(register).await,
                    None => None,
                };
                if export.asked.get() == turn {
                    export.hosted.set(hosted.unwrap_or_default());
                    refresh(&shared, &items);
                }
            });
        };
        let changed = check.clone();
        #[allow(deprecated)]
        bus.signal_subscribe(
            Some(WATCHER),
            Some(WATCHER),
            None,
            Some(WATCHER_PATH),
            None,
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, signal, _| {
                if signal.starts_with("StatusNotifierHost") {
                    changed(Some(false));
                }
            },
        );
        let gone = check.clone();
        let watch = gio::bus_watch_name_on_connection(
            &bus,
            WATCHER,
            gio::BusNameWatcherFlags::NONE,
            move |_, _, _| check(Some(true)),
            move |_, _| gone(None),
        );
        Ok(Placed {
            export,
            unwatch: Some(Box::new(move || gio::bus_unwatch_name(watch))),
        })
    }
}

/// Bring the window back when the last panel that shows an item goes.
fn refresh(shared: &Shared, items: &RefCell<Vec<Placed>>) {
    let kept = items.borrow().iter().any(|p| p.export.hosted.get());
    if shared.kept.replace(kept) && !kept && !shared.window.is_visible() {
        shared.show();
    }
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tests;

//! The GTK thread owns mounted children. The worker sees only their events.
use super::{Action, Sender, Target};
use crate::providers::Services;
pub use gtk4 as gtk;
use gtk4::prelude::*;
pub use qrcodegen;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

pub type Props = BTreeMap<String, String>;
pub type Factory = fn(Events) -> Box<dyn View>;

pub struct Bindings {
    pub package: &'static str,
    pub views: &'static [(&'static str, Factory)],
    pub present: Option<super::editor::Factory>,
}

pub trait View {
    fn child(&self) -> gtk::Widget;
    fn apply(&mut self, props: &Props) -> Result<(), String>;
}

struct Lease {
    retired: Arc<AtomicBool>,
    mounted: AtomicBool,
    pending: AtomicUsize,
}

impl Lease {
    fn active(&self) -> bool {
        self.mounted.load(Ordering::Acquire) && !self.retired.load(Ordering::Acquire)
    }

    fn revoke(&self) {
        self.mounted.store(false, Ordering::Release);
    }
}

pub(super) struct Message {
    lease: Arc<Lease>,
    pub value: String,
}

impl Message {
    pub fn active(&self) -> bool {
        self.lease.active()
    }
}

impl Drop for Message {
    fn drop(&mut self) {
        self.lease.pending.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Route {
    input: Sender<Action>,
    target: Target,
    lease: Arc<Lease>,
    session: Rc<str>,
}

#[derive(Clone)]
pub struct Events(Rc<Route>);

impl Events {
    pub fn session(&self) -> &str {
        &self.0.session
    }

    fn new(
        input: Sender<Action>,
        target: Target,
        retired: Arc<AtomicBool>,
        session: Rc<str>,
    ) -> Self {
        let lease = Arc::new(Lease {
            retired,
            mounted: AtomicBool::new(true),
            pending: AtomicUsize::new(0),
        });
        Self(Rc::new(Route {
            session,
            input,
            target,
            lease,
        }))
    }

    pub fn emit(&self, name: &str, arg: Option<serde_json::Value>) {
        let route = &self.0;
        let lease = &route.lease;
        if !lease.active()
            || lease
                .pending
                .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                    (n < 32).then_some(n + 1)
                })
                .is_err()
        {
            return;
        }
        let args: Vec<_> = arg.into_iter().collect();
        let message = Message {
            lease: lease.clone(),
            value: serde_json::json!({"exact:event":name,"args":args}).to_string(),
        };
        let _ = route.input.send(Action::Child(route.target, message));
    }
}

#[derive(Default)]
pub(super) struct Registry {
    factories: BTreeMap<String, (Factory, Arc<AtomicBool>)>,
    pub session: Rc<str>,
}

impl Registry {
    pub fn bind(
        plan: &exact_plan::Plan,
        calls: &Services,
        factories: &[Bindings],
    ) -> Result<Self, String> {
        if !cfg!(exact_native) && !plan.views.is_empty() {
            return Err("Linux views require a native scene".into());
        }
        let mut registry = Self {
            session: gtk::glib::uuid_string_random().as_str().into(),
            ..Self::default()
        };
        for row in &plan.views {
            let tag = plan.str(row.tag);
            let retired = calls.retirement(plan.str(row.package))?;
            let mut found = factories
                .iter()
                .filter(|binding| binding.package == plan.str(row.package))
                .flat_map(|binding| binding.views)
                .filter(|(key, _)| *key == tag);
            let (_, open) = found
                .next()
                .ok_or_else(|| format!("missing Linux view {tag}"))?;
            if found.next().is_some() {
                return Err(format!("ambiguous Linux view {tag}"));
            }
            registry.factories.insert(tag.into(), (*open, retired));
        }
        Ok(registry)
    }

    pub fn mount(&self, tag: &str, target: Target, input: Sender<Action>) -> Result<Mount, String> {
        let (open, retired) = self
            .factories
            .get(tag)
            .ok_or_else(|| format!("unregistered GTK child {tag}"))?;
        let events = Events::new(input, target, retired.clone(), self.session.clone());
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.set_overflow(gtk::Overflow::Hidden);
        let mut mount = Mount {
            tag: tag.to_owned(),
            frame,
            previous: None,
            lease: events.0.lease.clone(),
            view: None,
        };
        if mount.lease.active() {
            match catch_unwind(AssertUnwindSafe(|| {
                let view = open(events);
                let widget = view.child();
                widget.set_hexpand(true);
                widget.set_vexpand(true);
                mount.frame.append(&widget);
                view
            })) {
                Ok(view) => mount.view = Some(view),
                Err(_) => mount.failed(),
            }
        } else {
            mount.failed();
        }
        Ok(mount)
    }
}

pub(super) struct Mount {
    pub tag: String,
    pub frame: gtk::Box,
    lease: Arc<Lease>,
    previous: Option<String>,
    view: Option<Box<dyn View>>,
}

impl Mount {
    pub fn apply(&mut self, raw: &str) -> Result<(), String> {
        let Some(view) = &mut self.view else {
            return Ok(());
        };
        if !self.lease.active() {
            self.failed();
        } else if self.previous.as_deref() != Some(raw) {
            let props =
                serde_json::from_str(raw).map_err(|e| format!("invalid GTK properties: {e}"))?;
            match catch_unwind(AssertUnwindSafe(|| view.apply(&props))) {
                Ok(result) => result?,
                Err(_) => self.failed(),
            }
            self.previous = Some(raw.into());
        }
        Ok(())
    }

    fn failed(&mut self) {
        self.lease.retired.store(true, Ordering::Release);
        self.disconnect();
        self.frame
            .append(&gtk::Label::new(Some("Native view unavailable")));
    }

    fn disconnect(&mut self) {
        self.lease.revoke();
        if let Some(view) = self.view.take() {
            if catch_unwind(AssertUnwindSafe(|| drop(view))).is_err() {
                self.lease.retired.store(true, Ordering::Release);
            }
        }
        if let Some(child) = self.frame.first_child() {
            self.frame.remove(&child);
        }
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.disconnect();
    }
}

#[test]
fn seeded_old_widget_cannot_answer_after_remount() {
    let (tx, rx) = std::sync::mpsc::channel();
    let target = Target {
        node: 5,
        visit: 1,
        generation: 3,
    };
    let retired = Arc::default();
    let old = Events::new(tx.clone(), target, Arc::clone(&retired), "owned".into());
    for _ in 0..33 {
        old.emit("entered", Some("old".into()));
    }
    let queued = rx.try_iter().collect::<Vec<_>>();
    assert_eq!(queued.len(), 32);
    old.0.lease.revoke();
    old.emit("entered", None);
    assert!(rx.try_recv().is_err());
    let new = Events::new(tx, target, retired.clone(), "owned".into());
    new.emit("entered", Some("new".into()));
    let Action::Child(_, current) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(current.value, r#"{"args":["new"],"exact:event":"entered"}"#);
    assert!(current.active());
    for action in queued {
        assert!(matches!(action, Action::Child(_, message) if !message.active()));
    }
    retired.store(true, Ordering::Release);
    assert!(!current.active());
}

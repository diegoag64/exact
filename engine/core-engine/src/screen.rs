//! Visibility shared by the independently linked screen requests (LLP 1172.008.001 D1).
use alloc::{collections::BTreeSet, string::String};

/// What hides a node's subtree beside its own display: the route entries hidden now, read
/// once a revision, and the dialogs open.
pub(crate) struct Shown<'a> {
    routes: core::cell::OnceCell<BTreeSet<u64>>,
    open: &'a [String],
}

impl<'a> Shown<'a> {
    pub(super) fn new(open: &'a [String]) -> Self {
        Self {
            routes: core::cell::OnceCell::new(),
            open,
        }
    }
}

/// A dialog and whether it owns input. An alert popover acts as a dialog only while on top.
#[cfg(not(exact_core_product))]
pub(super) fn dialog(
    row: &exact_core::scene_delta::TextNode,
    top: Option<&str>,
) -> Option<(exact_core::SlotId, bool)> {
    use exact_core::scene_delta::StringProperty::{Id, RoleTokens, SemanticTag};
    use exact_core_plan::native_tables::is_alertdialog_role;

    let props = &row.properties;
    let active = top.is_some_and(|name| props.string(Id).is_some_and(|id| id == name));
    let dialog = props.string(SemanticTag).is_some_and(|tag| tag == "dialog");
    let alert = active
        && props
            .string(RoleTokens)
            .is_some_and(|role| role.with_str(is_alertdialog_role));
    (dialog || alert).then_some((row.id, active))
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    crate::CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Whether a node hides itself and its subtree: `display: none`, a `dialog` that is not
    /// open, or the content of a hidden route entry.
    pub(super) fn hidden(
        &self,
        row: &exact_core::scene_delta::TextNode,
        shown: &Shown<'_>,
    ) -> bool {
        use exact_core::scene_delta::StringProperty;
        if row
            .layout
            .is_some_and(|l| l.display == exact_core::style_ir::Display::None)
        {
            return true;
        }
        let props = &row.properties;
        if props
            .string(StringProperty::SemanticTag)
            .is_some_and(|tag| tag == "dialog")
        {
            let id = props.owned(StringProperty::Id).ok().flatten();
            if !id.is_some_and(|id| shown.open.contains(&id)) {
                return true;
            }
        }
        if !ROUTES || self.plan.router.is_none() {
            return false;
        }
        let Ok(Some(key)) = props.owned(StringProperty::NavigationKey) else {
            return false;
        };
        key.parse::<u64>().is_ok_and(|visit| {
            shown
                .routes
                .get_or_init(|| self.hidden_entries())
                .contains(&visit)
        })
    }

    pub(super) fn hidden_entries(&self) -> BTreeSet<u64> {
        let mut hidden = BTreeSet::new();
        // A holder starts eligible. Only visits that withdraw it belong in this set.
        self.visit_visibility(
            true,
            |_| Some(true),
            |id, _| {
                hidden.insert(id);
            },
        );
        hidden
    }

    /// Report changes for retained visits against the consumer's last delivery.
    /// A new visit has no previous value. Removal ends its owner's lifetime.
    /// Native stack orders are local to a tab, so walk the router from front
    /// to back. Only the projection assigns outlets,
    /// columns and hidden panes, including after a resize at the same URL.
    pub(super) fn visit_visibility(
        &self,
        foreground: bool,
        previous: impl Fn(u64) -> Option<bool>,
        mut changed: impl FnMut(u64, bool),
    ) {
        use exact_scene::Presentation;
        let Some(session) = &self.session else {
            return;
        };
        let Some((routes, value)) = session.route() else {
            return;
        };
        let Some(router) = routes.router(value) else {
            return;
        };
        let mut report = |id, visible| {
            if previous(id) != Some(visible) {
                changed(id, visible);
            }
        };
        if !foreground {
            for visit in router.tabs.iter().flat_map(|tab| &tab.stack) {
                report(visit.id, false);
            }
            return;
        }
        // A synchronous question can arrive before the changed scene is taken.
        let pending;
        let projection = match &self.view.last {
            Some(last) if !self.view.status.dirty() => last,
            _ => {
                let Ok((live, _)) = self.view.project::<EDITS>(&session.style_reader()) else {
                    return;
                };
                pending = live;
                &pending
            }
        };
        let tabbed = (routes.table.routes.iter()).any(|r| r.tab && r.name == router.tab);
        let mut pushed = BTreeSet::new();
        let mut fullscreen = false;
        for tab in router.tabs.iter().rev() {
            if tabbed && tab.name != router.tab {
                for visit in tab.stack.iter().rev() {
                    report(visit.id, false);
                }
                continue;
            }
            for visit in tab.stack.iter().rev() {
                let Some((entry, _)) = projection.tables.sides.entries.get(&visit.id) else {
                    continue;
                };
                let stack = (entry.outlet, entry.column, entry.modal_group);
                let visible = !entry.pane_hidden() && !fullscreen && !pushed.contains(&stack);
                report(visit.id, visible);
                if entry.presentation == Presentation::FullScreen as u32 {
                    fullscreen = true;
                } else if entry.presentation == Presentation::Push as u32 {
                    pushed.insert(stack);
                }
            }
        }
    }
}
